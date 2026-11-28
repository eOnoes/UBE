using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;

internal static partial class PackageGuestWindow
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Bounds { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorInfo { public int Size; public Bounds Monitor, Work; public uint Flags; }
    [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr window, out Bounds rect);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window, out Bounds rect);
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] private static extern bool IsZoomed(IntPtr window);
    [DllImport("user32.dll")] private static extern int GetWindowLong(IntPtr window, int index);
    [DllImport("user32.dll")] private static extern IntPtr MonitorFromWindow(IntPtr window, uint flags);
    [DllImport("user32.dll")] private static extern bool GetMonitorInfo(IntPtr monitor, ref MonitorInfo info);

    private static void VerifyWindow(Process game, string mode, int width = 0, int height = 0)
    {
        string measured = "no geometry available";
        Wait(game, () => {
            IntPtr window = game.MainWindowHandle;
            Bounds client, outer;
            var info = new MonitorInfo { Size = Marshal.SizeOf(typeof(MonitorInfo)) };
            if (!GetClientRect(window, out client) || !GetWindowRect(window, out outer) ||
                !GetMonitorInfo(MonitorFromWindow(window, 2), ref info)) return false;
            bool maximized = IsZoomed(window);
            bool caption = (GetWindowLong(window, -16) & 0x00c00000) != 0;
            bool covers = outer.Equals(info.Monitor);
            uint dpi = GetDpiForWindow(window);
            measured = String.Format("{0}x{1} DPI={2} caption={3} maximized={4} coversMonitor={5}",
                client.Right, client.Bottom, dpi, caption, maximized, covers);
            if (mode == "Fullscreen") return !caption && covers;
            if (mode == "Maximized") return caption && maximized;
            return caption && !maximized && dpi > 0 &&
                client.Right == Math.Round(width * dpi / 96.0) &&
                client.Bottom == Math.Round(height * dpi / 96.0);
        }, "Windows reports " + mode + " " + width + "x" + height, 15);
        Console.WriteLine("Windows verified " + mode + ": " + measured);
    }

    // Start from the first visible setting. Appending another setting after
    // the display controls must not change which one the test edits.
    private const int WindowSizeRow = 8, DisplayModeRow = 9;

    private static void OpenDisplayRow(Process game, ManualResetEventSlim opened, int row)
    {
        OpenMenu(game, opened);
        for (int i = 0; i < row; i++) Press(game, 0x28, 60);
    }

    private static void EditDisplay(Process game, ManualResetEventSlim opened, ManualResetEventSlim outcome,
                                    ManualResetEventSlim frame, int row, params uint[] keys)
    {
        OpenDisplayRow(game, opened, row);
        outcome.Reset();
        foreach (uint key in keys) Press(game, key, 60);
        Wait(game, () => outcome.IsSet, "settings action completed", 10);
        frame.Reset();
        Wait(game, () => frame.IsSet, "gameplay resumed after changing the display", 10);
    }

    private static void CheckDisplay(Process game, string phase, ManualResetEventSlim opened,
                                     ManualResetEventSlim saved, ManualResetEventSlim cancelled,
                                     ManualResetEventSlim writeFailed, ManualResetEventSlim frame)
    {
        // Measure the target in physical pixels even on a scaled guest desktop.
        const uint down = 0x28, left = 0x25, right = 0x27, apply = 0x0d, cancel = 0x1b;
        IntPtr oldDpi = SetThreadDpiAwarenessContext(new IntPtr(-4));
        try {
            if (phase == "display-first")
            {
                VerifyWindow(game, "Windowed", 800, 600);
                EditDisplay(game, opened, cancelled, frame, WindowSizeRow, left, down, right, down, right, cancel);
                VerifyWindow(game, "Windowed", 800, 600);
                string settings = Path.Combine(Environment.GetEnvironmentVariable("APPDATA"), @"ube-examples\persistence\settings.toml");
                if (File.Exists(settings)) throw new Exception("Cancelling display settings created a profile");
                EditDisplay(game, opened, saved, frame, WindowSizeRow, left, down, down, right, apply);
                VerifyWindow(game, "Windowed", 640, 480);
                // Force Windows to reject atomic replacement of this guest profile.
                // The prepared GPU preference and window mode must stay unapplied.
                OpenDisplayRow(game, opened, DisplayModeRow);
                saved.Reset();
                byte[] original = File.ReadAllBytes(settings);
                using (File.Open(settings, FileMode.Open, FileAccess.Read, FileShare.Read))
                {
                    foreach (uint key in new uint[] { right, down, right, apply }) Press(game, key, 60);
                    Wait(game, () => writeFailed.IsSet, "profile write failure reported", 10);
                    VerifyWindow(game, "Windowed", 640, 480);
                    if (saved.IsSet || !System.Linq.Enumerable.SequenceEqual(original, File.ReadAllBytes(settings)))
                        throw new Exception("Failed Apply changed the settings file or reported success");
                }
                Press(game, apply);
                Wait(game, () => saved.IsSet, "same draft applied after releasing the profile", 10);
                frame.Reset();
                Wait(game, () => frame.IsSet, "gameplay after retry", 10);
                VerifyWindow(game, "Maximized");
                EditDisplay(game, opened, saved, frame, DisplayModeRow, right, down, left, apply);
                VerifyWindow(game, "Fullscreen");
            }
            else if (phase == "display-fullscreen")
            {
                VerifyWindow(game, "Fullscreen");
                EditDisplay(game, opened, saved, frame, DisplayModeRow, right, down, left, apply);
                VerifyWindow(game, "Windowed", 640, 480);
            }
            else VerifyWindow(game, "Windowed", 640, 480);
        }
        finally {
            if (oldDpi != IntPtr.Zero) SetThreadDpiAwarenessContext(oldDpi);
        }
    }
}
