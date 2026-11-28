// Runs only in the disposable Windows desktop used by package_sandbox_check.py.
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.ServiceProcess;
using System.Threading;

internal static partial class PackageGuestWindow
{
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool PostMessage(IntPtr window, uint message, IntPtr key, IntPtr flags);

    [DllImport("user32.dll")]
    private static extern uint MapVirtualKey(uint key, uint mode);

    [DllImport("user32.dll")]
    private static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(IntPtr window);

    private static void Wait(Process game, Func<bool> ready, string description, int seconds)
    {
        var timer = Stopwatch.StartNew();
        while (timer.Elapsed.TotalSeconds < seconds)
        {
            game.Refresh();
            if (game.HasExited) throw new Exception("Game exited before " + description);
            if (ready()) return;
            Thread.Sleep(50);
        }
        throw new System.TimeoutException(description);
    }

    private static void Press(Process game, uint key, int holdMillis = 120)
    {
        game.Refresh();
        var window = game.MainWindowHandle;
        if (window == IntPtr.Zero || game.MainWindowTitle != "UBE persistence example")
            throw new Exception("Expected the launched game's native window");
        // Extended scan codes distinguish the arrow cluster from keypad digits.
        int scanFlags = 1 | ((int)MapVirtualKey(key, 0) << 16);
        if (key >= 0x25 && key <= 0x28) scanFlags |= 1 << 24;
        if (!PostMessage(window, 0x100, (IntPtr)key, (IntPtr)scanFlags))
            throw new Win32Exception();
        Thread.Sleep(holdMillis);
        if (!PostMessage(window, 0x101, (IntPtr)key, (IntPtr)(scanFlags | unchecked((int)0xc0000000))))
            throw new Win32Exception();
    }

    private static void OpenMenu(Process game, ManualResetEventSlim menuOpened)
    {
        menuOpened.Reset();
        Wait(game, () => {
            if (GetForegroundWindow() == game.MainWindowHandle) return true;
            SetForegroundWindow(game.MainWindowHandle);
            return false;
        }, "launched guest game owns keyboard focus", 15);
        // Opening is idempotent once the menu is active.
        for (int attempt = 0; attempt < 5 && !menuOpened.IsSet; attempt++)
        {
            Press(game, 0x71); // F2
            menuOpened.Wait(500);
        }
        Wait(game, () => menuOpened.IsSet, "expected settings loaded into menu", 15);
    }

    private static void Run(string phase)
    {
        bool restore = phase == "native-restore";
        bool menuFirst = phase == "settings-first", menuRestore = phase == "settings-restore";
        bool foreignSettings = phase == "settings-foreign";
        bool menuFallback = foreignSettings || phase == "settings-recovery";
        bool display = phase == "display-first" || phase == "display-fullscreen" || phase == "display-windowed";
        bool bindings = phase == "bindings-first" || phase == "bindings-restore";
        if (!bindings && !display && !menuFirst && !menuRestore && !menuFallback && !restore && phase != "native" && phase != "graphics-relaunch") throw new ArgumentException("Unknown native phase");
        string exe = Environment.GetEnvironmentVariable("UBE_TEST_EXE");
        string prefix = Path.Combine(@"C:\Results", phase);
        string audioMode = Environment.GetEnvironmentVariable("UBE_TEST_AUDIO");
        bool exerciseSilentSave = (phase == "native" || restore) && (audioMode == "silent" || audioMode == "recover");
        using (var game = new Process())
        using (var stdout = new StreamWriter(prefix + ".stdout.log"))
        using (var stderr = new StreamWriter(prefix + ".stderr.log"))
        using (var frame = new ManualResetEventSlim())
        using (var silent = new ManualResetEventSlim())
        using (var active = new ManualResetEventSlim())
        using (var footstep = new ManualResetEventSlim())
        using (var menuOpened = new ManualResetEventSlim())
        using (var menuSaved = new ManualResetEventSlim())
        using (var menuWriteFailed = new ManualResetEventSlim())
        using (var menuCancelled = new ManualResetEventSlim())
        using (var outcome = new ManualResetEventSlim())
        using (var resaved = new ManualResetEventSlim())
        {
            game.StartInfo = new ProcessStartInfo(exe) {
                WorkingDirectory = @"C:\UBE-Launch", UseShellExecute = false, CreateNoWindow = true,
                RedirectStandardOutput = true, RedirectStandardError = true
            };
            stdout.AutoFlush = stderr.AutoFlush = true;
            game.OutputDataReceived += delegate(object sender, DataReceivedEventArgs e) {
                if (e.Data == null) return;
                stdout.WriteLine(e.Data);
                if (e.Data.Contains("game settings opened") && e.Data.Contains(menuRestore || menuFallback ? "invert_y=true" : "invert_y=false")) menuOpened.Set();
                if (e.Data.Contains("game settings applied") && e.Data.Contains(menuFirst ? "invert_y=true" : "invert_y=false")) menuSaved.Set();
                if (e.Data.Contains("game settings save failed")) menuWriteFailed.Set();
                if (e.Data.Contains("game settings cancelled")) menuCancelled.Set();
                if (e.Data.Contains("audio output unavailable; continuing silently and retrying")) silent.Set();
                if (e.Data.Contains("audio initialized output=Some(")) active.Set();
                if (active.IsSet && e.Data.Contains("footstep playback requested")) footstep.Set();
            };
            game.ErrorDataReceived += delegate(object sender, DataReceivedEventArgs e) {
                if (e.Data == null) return;
                stderr.WriteLine(e.Data);
                if (!e.Data.StartsWith("PERSISTENCE_INPUT ", StringComparison.Ordinal)) return;
                if (e.Data.Contains("\"kind\":\"frame\"")) frame.Set();
                if (e.Data.Contains(restore ? "Ok(Loaded {" : "Ok(Saved {")) outcome.Set();
                if (e.Data.Contains("Ok(Saved { generation: 2,")) resaved.Set();
            };
            game.Start();
            try
            {
                game.BeginOutputReadLine();
                game.BeginErrorReadLine();
                Wait(game, () => game.MainWindowTitle == "UBE persistence example" && frame.IsSet,
                     "native game window and first gameplay frame", 60);
                if (bindings) CheckBindings(game, phase, menuOpened, menuSaved, menuCancelled, outcome, frame);
                else if (display) CheckDisplay(game, phase, menuOpened, menuSaved, menuCancelled, menuWriteFailed, frame);
                else if (menuFirst || menuRestore || menuFallback)
                {
                    string settings = Path.Combine(Environment.GetEnvironmentVariable("APPDATA"), @"ube-examples\persistence\settings.toml");
                    byte[] before = File.Exists(settings) ? File.ReadAllBytes(settings) : null;
                    OpenMenu(game, menuOpened);
                    Press(game, 0x28); // Down to inverted mouse Y
                    Press(game, 0x27); // Right to toggle
                    Press(game, 0x28); // Change master volume in the discarded draft too.
                    Press(game, 0x25);
                    Press(game, 0x1B); // Escape cancels
                    Wait(game, () => menuCancelled.IsSet, "cancelled draft", 15);
                    byte[] after = File.Exists(settings) ? File.ReadAllBytes(settings) : null;
                    if ((before == null) != (after == null) || (before != null && !System.Linq.Enumerable.SequenceEqual(before, after)))
                        throw new Exception("Cancel changed persisted settings");
                    if (menuFirst && before != null) throw new Exception("Expected a fresh guest settings profile");
                    OpenMenu(game, menuOpened);
                    Press(game, 0x28);
                    Press(game, 0x27);
                    // Distinct levels reveal swapped controls. The second launch adjusts
                    // each restored level once. The third saves the recovered mix as-is.
                    if (!menuFallback)
                    {
                        for (int bus = 0; bus < 6; bus++)
                        {
                            Press(game, 0x28);
                            int presses = menuFirst ? bus + 1 : 1;
                            for (int i = 0; i < presses; i++)
                                Press(game, menuFirst ? 0x25u : 0x27u);
                        }
                    }
                    Press(game, 0x0D); // Enter applies.
                    if (foreignSettings)
                    {
                        Wait(game, () => menuWriteFailed.IsSet, "foreign settings protected on Apply", 15);
                        if (!System.Linq.Enumerable.SequenceEqual(before, File.ReadAllBytes(settings)))
                            throw new Exception("Apply replaced foreign settings");
                    }
                    else
                    {
                        Wait(game, () => menuSaved.IsSet && File.Exists(settings), "live change and persisted settings", 15);
                    }
                    File.Copy(settings, prefix + ".toml");
                }
                else if (phase == "graphics-relaunch" && (audioMode == "silent" || audioMode == "recover"))
                {
                    // The earlier native restore reopens audio only in recovery mode.
                    Wait(game, () => audioMode == "recover" ? active.IsSet : silent.IsSet,
                         "audio state after graphics relaunch", 20);
                }
                else if (exerciseSilentSave)
                {
                    Wait(game, () => silent.IsSet, "observed silent audio fallback", 20);
                    if (!restore)
                    {
                        Press(game, 0x45); // E opens the two doors.
                        Press(game, 0x56); // V changes camera.
                        Press(game, 0x44, 1000); // D moves the player.
                        Thread.Sleep(800); // Release movement and let the grounded character settle.
                    }
                    Press(game, restore ? 0x76u : 0x75u);  // F7 restores; F6 saves.
                    Wait(game, () => outcome.IsSet, restore ? "native load" : "native save", 25);
                    if (restore)
                    {
                        Press(game, 0x75u);
                        Wait(game, () => resaved.IsSet, "second native save generation", 25);
                    }
                    if (restore && audioMode == "recover")
                    {
                        if (!String.Equals(Environment.UserName, "WDAGUtilityAccount", StringComparison.OrdinalIgnoreCase)
                            || !String.Equals(AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\'), @"C:\Check",
                                             StringComparison.OrdinalIgnoreCase))
                            throw new Exception("Audio recovery requires the isolated guest desktop");
                        using (var service = new ServiceController("Audiosrv"))
                        {
                            if (service.Status != ServiceControllerStatus.Stopped || active.IsSet)
                                throw new Exception("Expected unavailable audio through native restore");
                            service.Start();
                            service.WaitForStatus(ServiceControllerStatus.Running, TimeSpan.FromSeconds(15));
                        }
                        Wait(game, () => active.IsSet, "audio output reopened", 45);
                        frame.Reset();
                        Press(game, 0x44, 1500);
                        Wait(game, () => frame.IsSet, "gameplay frame after audio recovery", 10);
                        Wait(game, () => footstep.IsSet, "footstep admitted after audio recovery", 10);
                        Console.WriteLine("Native game continued after its audio output reopened");
                    }
                }
                if (!game.CloseMainWindow() || !game.WaitForExit(15000) || game.ExitCode != 0)
                    throw new Exception("Game window did not close normally");
            }
            finally
            {
                if (!game.HasExited) game.Kill();
                game.WaitForExit(); // Drain both output readers before closing the logs.
            }
        }
        Console.WriteLine("Native game window closed normally");
    }

    private static int Main(string[] args)
    {
        try {
            if (args[0] == "graphics-failure") CheckGraphicsFailure();
            else Run(args[0]);
            return 0;
        }
        catch (Exception e) { Console.Error.WriteLine(e); return 1; }
    }
}
