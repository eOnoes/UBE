// Drive one native district benchmark through messages to its own window only.
// Compile with the Windows .NET Framework C# compiler. No global key injection.
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;

internal static class NativeDistrictWindow
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Rect { public int Left, Top, Right, Bottom; }

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool PostMessage(IntPtr window, uint message, IntPtr key, IntPtr flags);
    [DllImport("user32.dll")]
    private static extern uint MapVirtualKey(uint key, uint type);
    [DllImport("user32.dll")]
    private static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")]
    private static extern bool SetProcessDPIAware();

    private static void Key(IntPtr window, char key, bool down)
    {
        int flags = 1 | ((int)MapVirtualKey(key, 0) << 16);
        if (!down) flags |= unchecked((int)0xc0000000);
        if (!PostMessage(window, down ? 0x100u : 0x101u, (IntPtr)key, (IntPtr)flags))
            throw new Win32Exception();
    }

    private static string QuotePath(string path)
    {
        return "\"" + Path.GetFullPath(path).TrimEnd(Path.DirectorySeparatorChar) + "\"";
    }

    // EXE ASSET_DIR NEW_RUN_DIR WORKERS PROPS SECONDS WIDTH HEIGHT
    private static int Main(string[] args)
    {
        if (args.Length != 8) return 2;
        SetProcessDPIAware();
        string counts = "";
        for (int i = 3; i < args.Length; i++)
            counts += " " + uint.Parse(args[i], CultureInfo.InvariantCulture).ToString(CultureInfo.InvariantCulture);
        using (var watchdog = new System.Timers.Timer((uint.Parse(args[5]) + 120.0) * 1000.0))
        using (var game = new Process())
        {
            game.StartInfo = new ProcessStartInfo(Path.GetFullPath(args[0]),
                QuotePath(args[1]) + " " + QuotePath(args[2]) + counts + " --native") {
                UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true
            };
            game.Start();
            watchdog.AutoReset = false;
            watchdog.Elapsed += delegate {
                try {
                    if (!game.HasExited) { Console.Error.WriteLine("Native district benchmark timed out"); game.Kill(); }
                } catch (InvalidOperationException) { } // Normal exit raced the deadline.
            };
            watchdog.Start();
            char held = '\0';
            bool closeRequested = false;
            try {
                string line;
                while ((line = game.StandardOutput.ReadLine()) != null) {
                    Console.WriteLine(line);
                    if (!line.StartsWith("NATIVE_ROUTE ", StringComparison.Ordinal)) continue;
                    game.Refresh();
                    var window = game.MainWindowHandle;
                    if (window == IntPtr.Zero || game.MainWindowTitle != "UBE native district benchmark")
                        throw new Exception("Could not identify the benchmark process's own window");
                    Rect rect;
                    if (!GetClientRect(window, out rect) || rect.Right - rect.Left != int.Parse(args[6])
                            || rect.Bottom - rect.Top != int.Parse(args[7]))
                        throw new Exception("Native game client extent differs from the requested pixels");
                    if (held != '\0') Key(window, held, false);
                    if (line == "NATIVE_ROUTE CLOSE") {
                        held = '\0';
                        if (!game.CloseMainWindow()) throw new Exception("Could not close the game window");
                        closeRequested = true;
                    } else if (line == "NATIVE_ROUTE A" || line == "NATIVE_ROUTE D") {
                        held = line[line.Length - 1];
                        Key(window, held, true);
                    } else throw new Exception("Unknown route instruction");
                }
                game.WaitForExit();
                if (!closeRequested) Console.Error.WriteLine("Game exited before route completion, status 0x{0:X8}", game.ExitCode);
                return closeRequested || game.ExitCode != 0 ? game.ExitCode : 1;
            } finally {
                watchdog.Stop();
                if (!game.HasExited) { game.Kill(); game.WaitForExit(); }
            }
        }
    }
}
