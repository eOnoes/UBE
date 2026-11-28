"""Measure actual stationary/moving client pixels with a static public-API fixture.

Captures only the owned foreground client rectangle. Buffers stay in memory
until capture ends so PNG encoding cannot create false low sampling cadence.
"""
from __future__ import annotations
from native_env import native_env
import argparse
import ctypes
from ctypes import wintypes
import json
from pathlib import Path
import statistics
import subprocess
import time
from PIL import Image, ImageChops
from input_smoke import post_message, WM_KEYDOWN, WM_KEYUP
from render_smoke import DEFAULT_BACKGROUND, user32, wait_for_window, WM_CLOSE
from window_capture import gdi32, BitmapInfo, DIB_RGB_COLORS

user32.GetDC.argtypes = [wintypes.HWND]
user32.GetDC.restype = wintypes.HDC
user32.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
user32.ReleaseDC.restype = ctypes.c_int
gdi32.BitBlt.argtypes = [wintypes.HDC, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wintypes.HDC, ctypes.c_int, ctypes.c_int, wintypes.DWORD]
gdi32.BitBlt.restype = wintypes.BOOL

user32.GetWindow.argtypes = [wintypes.HWND, wintypes.UINT]
user32.GetWindow.restype = wintypes.HWND
user32.IsWindowVisible.argtypes = [wintypes.HWND]
dwm = ctypes.WinDLL("dwmapi")
dwm.DwmGetWindowAttribute.argtypes = [wintypes.HWND, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD]


def client_bounds(hwnd):
    rect = wintypes.RECT()
    origin = wintypes.POINT()
    if not user32.GetClientRect(hwnd, ctypes.byref(rect)) or not user32.ClientToScreen(hwnd, ctypes.byref(origin)):
        raise ctypes.WinError(ctypes.get_last_error())
    return origin.x, origin.y, rect.right, rect.bottom


class ClientCapture:
    def __init__(self, hwnd):
        self.hwnd = hwnd
        self.x, self.y, self.width, self.height = client_bounds(hwnd)
        self.require_visible_client()
        self.screen = user32.GetDC(None)
        self.dc = gdi32.CreateCompatibleDC(self.screen)
        self.bitmap = gdi32.CreateCompatibleBitmap(self.screen, self.width, self.height)
        if not self.screen or not self.dc or not self.bitmap:
            self.close()
            raise OSError('Could not allocate client capture resources')
        self.old = gdi32.SelectObject(self.dc, self.bitmap)
        self.info = BitmapInfo()
        self.info.header.size = ctypes.sizeof(self.info.header)
        self.info.header.width = self.width
        self.info.header.height = -self.height
        self.info.header.planes = 1
        self.info.header.bit_count = 32
        self.pixels = (ctypes.c_ubyte * (self.width * self.height * 4))()

    def require_visible_client(self):
        if user32.GetForegroundWindow() != self.hwnd:
            raise RuntimeError("Interpolation test window lost focus")
        if client_bounds(self.hwnd) != (self.x, self.y, self.width, self.height):
            raise RuntimeError("Interpolation test window moved or resized")
        # BitBlt samples the presented desktop. A topmost popup can cover the
        # client without taking focus, so check windows above the test window.
        seen = set()
        other = user32.GetWindow(self.hwnd, 3)  # GW_HWNDPREV
        while other:
            if other in seen:
                raise RuntimeError("Window stacking changed during capture")
            seen.add(other)
            rect = wintypes.RECT()
            if user32.IsWindowVisible(other) and user32.GetWindowRect(other, ctypes.byref(rect)):
                if (rect.left < self.x + self.width and rect.right > self.x
                        and rect.top < self.y + self.height and rect.bottom > self.y):
                    cloaked = wintypes.DWORD()
                    result = dwm.DwmGetWindowAttribute(other, 14, ctypes.byref(cloaked), ctypes.sizeof(cloaked))
                    if result != 0 or not cloaked.value:
                        raise RuntimeError("Interpolation test client is covered by another window")
            other = user32.GetWindow(other, 3)

    def capture(self):
        self.require_visible_client()
        if not gdi32.BitBlt(self.dc, 0, 0, self.width, self.height, self.screen, self.x, self.y, 0x00CC0020):
            raise ctypes.WinError(ctypes.get_last_error())
        gdi32.SelectObject(self.dc, self.old)
        try:
            rows = gdi32.GetDIBits(self.dc, self.bitmap, 0, self.height, self.pixels, ctypes.byref(self.info), DIB_RGB_COLORS)
        finally:
            gdi32.SelectObject(self.dc, self.bitmap)
        if rows != self.height:
            raise OSError('Incomplete client capture')
        self.require_visible_client()
        return Image.frombytes('RGB', (self.width, self.height), bytes(self.pixels), 'raw', 'BGRX')

    def close(self):
        if getattr(self, 'old', None): gdi32.SelectObject(self.dc, self.old)
        if getattr(self, 'bitmap', None): gdi32.DeleteObject(self.bitmap)
        if getattr(self, 'dc', None): gdi32.DeleteDC(self.dc)
        if getattr(self, 'screen', None): user32.ReleaseDC(None, self.screen)
        self.old = self.bitmap = self.dc = self.screen = None

def sequence(capture, count):
    rows = []
    start = time.perf_counter()
    for n in range(count):
        delay = start + n / 120 - time.perf_counter()
        if delay > 0: time.sleep(delay)
        before = time.perf_counter()
        frame = capture.capture()
        after = time.perf_counter()
        rows.append(((before + after) * 0.5, frame))
    return rows

def horizontal_bounds(frame):
    # Ignore the rounded window corners, and measure geometry rather than tiny
    # texture/color changes from Rapier's resting-contact numerical motion.
    frame = frame.crop((16,16,frame.width-16,frame.height-16))
    channels = ImageChops.difference(frame, Image.new('RGB', frame.size, DEFAULT_BACKGROUND)).split()
    mask = ImageChops.lighter(ImageChops.lighter(channels[0],channels[1]),channels[2]).point(lambda v: 255 if v > 30 else 0)
    box = mask.getbbox()
    if box is None: raise AssertionError('No visible static geometry')
    return box[0], box[2]

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--executable', type=Path, required=True)
    parser.add_argument('--output-dir', type=Path, required=True)
    args = parser.parse_args()
    exe, out = args.executable.resolve(), args.output_dir.resolve()
    out.mkdir(parents=True, exist_ok=True)
    capture = None
    with (out/'stdout.log').open('wb') as stdout, (out/'stderr.log').open('wb') as stderr:
        proc = subprocess.Popen([str(exe), 'interpolation'], cwd=exe.parent.parent.parent, stdout=stdout, stderr=stderr, env=native_env())
        try:
            hwnd = wait_for_window('UBE Mutation Check - interpolation', proc, 20)
            owner = wintypes.DWORD()
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
            if owner.value != proc.pid:
                raise RuntimeError("Interpolation test window belongs to another process")
            if not user32.SetWindowPos(hwnd, -1, 160, 100, 640, 480, 0):
                raise ctypes.WinError(ctypes.get_last_error())
            user32.SetForegroundWindow(hwnd)
            time.sleep(1.0)
            capture = ClientCapture(hwnd)
            still = sequence(capture, 16)
            post_message(hwnd, WM_KEYDOWN, 0x44, 1 | (0x20 << 16))
            time.sleep(0.05)
            moving = sequence(capture, 72)
            post_message(hwnd, WM_KEYUP, 0x44, 1 | (0x20 << 16) | 0xC0000000)
            post_message(hwnd, WM_CLOSE)
            if proc.wait(timeout=8) != 0: raise AssertionError('Unclean native shutdown')
        finally:
            try:
                if capture: capture.close()
            finally:
                if proc.poll() is None: proc.kill(); proc.wait(timeout=5)
    for n in (0, 24, 48, 71): moving[n][1].save(out/f'motion-{n:02d}.png')
    still[0][1].save(out/'stationary.png')
    cadence = (len(moving)-1)/(moving[-1][0]-moving[0][0])
    (out/'capture-timing.json').write_text(json.dumps({
        'target_hz': 120, 'sample_hz': cadence,
        'stationary_timestamps': [t for t, _ in still],
        'moving_timestamps': [t for t, _ in moving],
    }, indent=2), encoding='utf-8')
    if cadence < 100:
        raise AssertionError(
            f'120 Hz continuity not verified: sampled {cadence:.1f} times/s; '
            'the acceptance check requires at least 100 samples/s. See capture-timing.json.'
        )
    still_bounds = [horizontal_bounds(frame) for _, frame in still]
    moving_bounds = [horizontal_bounds(frame) for _, frame in moving]
    still_centers = [(left+right)*0.5 for left,right in still_bounds]
    still_range = max(still_centers)-min(still_centers)
    changed = [a != b for a,b in zip(moving_bounds,moving_bounds[1:])]
    intervals = [(b[0]-a[0])*1000 for a,b in zip(moving,moving[1:])]
    ratio = sum(changed)/len(changed)
    report = {'stationary_horizontal_range_px':still_range,'moving_changed_pairs':sum(changed),'moving_pairs':len(changed),'changed_ratio':ratio,'capture_samples_per_second':cadence,'median_capture_interval_ms':statistics.median(intervals),'max_capture_interval_ms':max(intervals),'method':'120 Hz scheduled foreground-client GDI capture, static model, no HUD or object animation; horizontal geometry bounds while strafing D; PNG written after sampling','high_refresh_status':'PASS' if still_range <= 1 and cadence >= 100 and ratio >= 0.8 else 'NOT VERIFIED','moving_horizontal_bounds':moving_bounds,'timestamps':[x[0] for x in moving]}
    (out/'results.json').write_text(json.dumps(report,indent=2),encoding='utf-8')
    if still_range > 1: raise AssertionError('Static fixture/capture is not stable; cannot attribute change to movement')
    if ratio < 0.45: raise AssertionError('Insufficient visible movement')
    if report['high_refresh_status'] != 'PASS': raise AssertionError(f'120 Hz continuity not verified: {cadence:.1f} samples/s, {ratio:.1%} changed')
    print(json.dumps({k:v for k,v in report.items() if k not in ('timestamps','moving_horizontal_bounds')},indent=2))

if __name__ == '__main__': main()
