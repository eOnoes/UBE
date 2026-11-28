"""Bounded read-only watcher: bind the owner's launcher PID, image and birth time.

Start this monitor before the owner launches the queue. It opens no window,
sends no input and changes no process/desktop permissions or test status.
"""
import argparse
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import time


def kernel():
    api=ctypes.WinDLL('kernel32',use_last_error=True)
    api.GetCurrentProcess.restype=wintypes.HANDLE
    api.OpenProcess.argtypes=[wintypes.DWORD,wintypes.BOOL,wintypes.DWORD];api.OpenProcess.restype=wintypes.HANDLE
    api.CloseHandle.argtypes=[wintypes.HANDLE]
    api.WaitForSingleObject.argtypes=[wintypes.HANDLE,wintypes.DWORD];api.WaitForSingleObject.restype=wintypes.DWORD
    api.GetProcessTimes.argtypes=[wintypes.HANDLE,*([ctypes.POINTER(wintypes.FILETIME)]*4)];api.GetProcessTimes.restype=wintypes.BOOL
    api.QueryFullProcessImageNameW.argtypes=[wintypes.HANDLE,wintypes.DWORD,wintypes.LPWSTR,ctypes.POINTER(wintypes.DWORD)];api.QueryFullProcessImageNameW.restype=wintypes.BOOL
    return api


def identity(api,handle):
    times=[wintypes.FILETIME() for _ in range(4)]
    if not api.GetProcessTimes(handle,*[ctypes.byref(value) for value in times]):
        raise ctypes.WinError(ctypes.get_last_error())
    length=wintypes.DWORD(32768);image=ctypes.create_unicode_buffer(length.value)
    if not api.QueryFullProcessImageNameW(handle,0,image,ctypes.byref(length)):
        raise ctypes.WinError(ctypes.get_last_error())
    return dict(birth_filetime=(times[0].dwHighDateTime<<32)|times[0].dwLowDateTime,image=image.value)


def current_identity():
    api=kernel()
    return identity(api,api.GetCurrentProcess())


def read_state(path):
    # Allow atomic publication while reading; ordinary Windows CRT file opens can
    # deny deletion/rename and make the observer interfere with the state writer.
    api=kernel()
    api.CreateFileW.argtypes=[wintypes.LPCWSTR,wintypes.DWORD,wintypes.DWORD,wintypes.LPVOID,wintypes.DWORD,wintypes.DWORD,wintypes.HANDLE]
    api.CreateFileW.restype=wintypes.HANDLE
    api.ReadFile.argtypes=[wintypes.HANDLE,wintypes.LPVOID,wintypes.DWORD,ctypes.POINTER(wintypes.DWORD),wintypes.LPVOID]
    api.ReadFile.restype=wintypes.BOOL
    handle=api.CreateFileW(str(path),0x80000000,7,None,3,0x80,None)  # Read; share read/write/delete; existing only.
    if handle==ctypes.c_void_p(-1).value:raise ctypes.WinError(ctypes.get_last_error())
    try:
        buffer=ctypes.create_string_buffer(65537);count=wintypes.DWORD()
        if not api.ReadFile(handle,buffer,len(buffer),ctypes.byref(count),None):
            raise ctypes.WinError(ctypes.get_last_error())
        if count.value>65536:raise ValueError('Native state exceeds the 64 KiB monitor bound')
        return json.loads(buffer.raw[:count.value].decode('utf-8'))
    finally:api.CloseHandle(handle)


class ProcessLease:
    def __init__(self,pid,expected):
        self.api=kernel();self.handle=None
        if not isinstance(pid,int) or pid<=0:
            raise ValueError('Expected a positive launcher PID')
        handle=self.api.OpenProcess(0x101000,False,pid)  # Query limited information + synchronize only.
        if not handle:raise ctypes.WinError(ctypes.get_last_error())
        try:
            if identity(self.api,handle)!=expected:
                raise RuntimeError('Launcher process identity differs; PID may have been reused')
        except BaseException:
            self.api.CloseHandle(handle);raise
        self.handle=handle

    def alive(self):
        value=self.api.WaitForSingleObject(self.handle,0)
        if value not in [0,258]:raise ctypes.WinError(ctypes.get_last_error())
        return value==258

    def close(self):
        if self.handle:
            self.api.CloseHandle(self.handle);self.handle=None


def watch(session,max_seconds=1200,start_seconds=180):
    import desktop_acceptance as d
    session=session.resolve()
    if session.parent!=d.BASE.resolve() or not session.name.startswith('desktop-local-'):
        raise ValueError('Monitor session must be a direct owned native test directory')
    if not 1<=start_seconds<=max_seconds<=1800:
        raise ValueError('Monitor must have bounded start/total durations of at most 1800 seconds')
    began=time.monotonic();lease=None;last=None;last_print=0;seen_running=False
    try:
        while time.monotonic()-began<max_seconds:
            try:state=read_state(session/'state.json')
            except (OSError,ValueError) as error:
                print(json.dumps(dict(status='OBSERVATION_RETRY',observation_error=str(error))),flush=True)
                time.sleep(.5);continue  # Never treat a transient read as a terminal test result.
            report=dict(status=state['status'],pid=state.get('pid'),active=state.get('active'),
                        completed=state.get('completed',0),live=None,identity_verified=False)
            if state['status']=='RUNNING':
                seen_running=True
                try:
                    if lease is None:lease=ProcessLease(state['pid'],state['process_identity'])
                    report.update(live=lease.alive(),identity_verified=True)
                except (OSError,RuntimeError,KeyError) as error:
                    # An observation failure is not evidence that the tests stopped.
                    report['observation_error']=str(error)
            if report!=last or time.monotonic()-last_print>=30:
                try:d.write_json(session/'monitor-state.json',dict(report,time_unix_s=time.time()))
                except OSError as error:report['monitor_artifact_error']=str(error)
                print(json.dumps(report),flush=True);last=report;last_print=time.monotonic()
            if state['status'] in ['PASSED','FAILED']:
                return 0 if state['status']=='PASSED' else 1
            if report['live'] is False:
                # Re-read once: the final status may have landed between the read and handle signal.
                try:final=read_state(session/'state.json')
                except (OSError,ValueError):time.sleep(.5);continue
                if final['status'] in ['PASSED','FAILED']:
                    print(json.dumps(dict(status=final['status'],pid=state['pid'],live=False)),flush=True)
                    return 0 if final['status']=='PASSED' else 1
                print('Launcher handle exited before writing a terminal status; test outcome remains incomplete.',flush=True)
                return 2
            if not seen_running and time.monotonic()-began>=start_seconds:
                print('Monitor start wait expired; queue was not started. No test status changed.',flush=True)
                return 3
            time.sleep(.5)
        print('Monitor observation duration expired; do not infer that tests stopped or restart them.',flush=True)
        return 4
    finally:
        if lease is not None:lease.close()


if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('--session',type=Path,required=True)
    parser.add_argument('--max-seconds',type=int,default=1200);parser.add_argument('--start-seconds',type=int,default=180)
    args=parser.parse_args();raise SystemExit(watch(args.session,args.max_seconds,args.start_seconds))
