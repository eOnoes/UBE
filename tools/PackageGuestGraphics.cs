using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;

internal static partial class PackageGuestWindow
{
    private delegate bool VisitWindow(IntPtr window, IntPtr param);
    [DllImport("user32.dll")] private static extern bool EnumWindows(VisitWindow visit, IntPtr param);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, VisitWindow visit, IntPtr param);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr window, StringBuilder text, int length);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder text, int length);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr SendMessageTimeout(IntPtr window, uint message, UIntPtr wParam, StringBuilder text, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);

    private static IntPtr FindNotice(int? pid, string ending)
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows(delegate(IntPtr window, IntPtr ignored) {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if ((pid.HasValue && owner != pid.Value) || !IsWindowVisible(window)) return true;
            var text = new StringBuilder(256);
            GetClassName(window, text, text.Capacity);
            if (text.ToString() != "#32770") return true;
            GetWindowText(window, text, text.Capacity);
            if (!text.ToString().StartsWith("Depot Row", StringComparison.Ordinal) ||
                !text.ToString().EndsWith(ending, StringComparison.Ordinal)) return true;
            found = window;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    private static string NoticeText(IntPtr dialog, out IntPtr ok)
    {
        var labels = new List<string>();
        IntPtr button = IntPtr.Zero;
        EnumChildWindows(dialog, delegate(IntPtr control, IntPtr ignored) {
            var text = new StringBuilder(4096);
            UIntPtr length;
            if (SendMessageTimeout(control, 0x000D, (UIntPtr)text.Capacity, text, 2, 1000, out length) != IntPtr.Zero && length != UIntPtr.Zero)
            {
                string label = text.ToString();
                labels.Add(label);
                text.Clear();
                GetClassName(control, text, text.Capacity);
                if (text.ToString() == "Button" && label.Replace("&","") == "OK") button = control;
            }
            return true;
        }, IntPtr.Zero);
        ok = button;
        return string.Join(Environment.NewLine, labels);
    }

    private static string[] ProfileSnapshot(string profile)
    {
        var rows = new List<string>();
        foreach (string file in Directory.GetFiles(profile, "*", SearchOption.AllDirectories))
        {
            string relative = file.Substring(profile.Length + 1);
            if (relative.StartsWith(@"logs\", StringComparison.OrdinalIgnoreCase)) continue;
            using (var stream = File.OpenRead(file))
            using (var hash = SHA256.Create()) {
                rows.Add(relative + "\t" + BitConverter.ToString(hash.ComputeHash(stream)).Replace("-", ""));
            }
        }
        return rows.OrderBy(s => s, StringComparer.Ordinal).ToArray();
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool TerminateProcess(IntPtr process, uint exitCode);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetExitCodeProcess(IntPtr process, out uint exitCode);

    private static void CheckAbnormalExit(string profile)
    {
        var before = ProfileSnapshot(profile);
        string report = Path.Combine(profile, @"logs\native-exit-0.txt");
        if (File.Exists(report)) throw new Exception("Orderly exits unexpectedly produced a native incident");
        using (var game = new Process())
        {
            game.StartInfo = new ProcessStartInfo(Environment.GetEnvironmentVariable("UBE_TEST_EXE")) {
                WorkingDirectory = @"C:\UBE-Launch", UseShellExecute = false, CreateNoWindow = true
            };
            game.StartInfo.EnvironmentVariables["UBE_PLAYTEST_DISABLE_DX12"] = "1";
            game.Start();
            try
            {
                Wait(game, () => FindNotice(game.Id, "Graphics unavailable") != IntPtr.Zero, "game in startup", 35);
                // Exercise the real parent-process exit path with a controlled status.
                const uint status = 0xc0000005;
                if (!TerminateProcess(game.Handle, status)) throw new System.ComponentModel.Win32Exception();
                if (!game.WaitForExit(10000) || (uint)game.ExitCode != status)
                    throw new Exception("Test game did not exit with the requested native status");
                IntPtr dialog = IntPtr.Zero;
                var timer = Stopwatch.StartNew();
                while ((dialog = FindNotice(null, "Unexpected exit")) == IntPtr.Zero && timer.ElapsedMilliseconds < 15000)
                    System.Threading.Thread.Sleep(50);
                if (dialog == IntPtr.Zero) throw new Exception("The observer did not display its incident report");
                uint owner;
                GetWindowThreadProcessId(dialog, out owner);
                using (var observer = Process.GetProcessById((int)owner))
                {
                    if (owner == game.Id || !String.Equals(observer.MainModule.FileName, game.StartInfo.FileName, StringComparison.OrdinalIgnoreCase))
                        throw new Exception("Incident dialog belongs to an unexpected process");
                    IntPtr ok;
                    string notice = NoticeText(dialog, out ok);
                    if (!notice.Contains(report) || !notice.Contains("0xC0000005") || ok == IntPtr.Zero)
                        throw new Exception("Incorrect incident dialog: " + notice);
                    string detail = File.ReadAllText(report);
                    if (!detail.Contains("Process: " + game.Id + "\n") || !detail.Contains("Windows exit code: 0xC0000005"))
                        throw new Exception("The report does not identify the terminated game");
                    File.WriteAllText(@"C:\Results\native-exit-dialog.txt",notice);
                    File.Copy(report, @"C:\Results\native-exit-report.txt");
                    IntPtr handle = observer.Handle;
                    uint observerStatus;
                    if (!PostMessage(ok, 0x00f5, IntPtr.Zero, IntPtr.Zero) || !observer.WaitForExit(10000) ||
                        !GetExitCodeProcess(handle, out observerStatus) || observerStatus != 0)
                        throw new Exception("Incident dialog failed to dismiss cleanly");
                }
            }
            finally { if (!game.HasExited) game.Kill(); }
        }
        if (!before.SequenceEqual(ProfileSnapshot(profile))) throw new Exception("Native exit changed player data");
    }

    private static void CheckGraphicsFailure()
    {
        string profile = Path.Combine(Environment.GetEnvironmentVariable("APPDATA"), @"ube-examples\persistence");
        string result = @"C:\Results";
        if (!File.Exists(Path.Combine(profile, @"saves\package-check.save")) || !File.Exists(Path.Combine(profile, "settings.toml")))
            throw new Exception("Expected an existing install-check save and preferences");
        File.WriteAllLines(Path.Combine(result, "graphics-before.tsv"), ProfileSnapshot(profile));
        using (var game = new Process())
        {
            var start = new ProcessStartInfo(Environment.GetEnvironmentVariable("UBE_TEST_EXE")) {
                WorkingDirectory = @"C:\UBE-Launch", UseShellExecute = false, CreateNoWindow = true,
                RedirectStandardOutput = true, RedirectStandardError = true
            };
            start.EnvironmentVariables["UBE_PLAYTEST_DISABLE_DX12"] = "1";
            start.EnvironmentVariables["UBE_PERSISTENCE_TEST_TRACE"] = "1";
            start.EnvironmentVariables["RUST_LOG"] = "off";
            game.StartInfo = start;
            game.Start();
            var stdout = game.StandardOutput.ReadToEndAsync();
            var stderr = game.StandardError.ReadToEndAsync();
            try
            {
                IntPtr dialog = IntPtr.Zero;
                Wait(game, () => (dialog = FindNotice(game.Id, "Graphics unavailable")) != IntPtr.Zero, "visible graphics error dialog", 35);
                IntPtr ok;
                string message = NoticeText(dialog, out ok);
                File.WriteAllText(Path.Combine(result,"graphics-dialog.txt"),message);
                string log = Path.Combine(profile, @"logs\game-0.log");
                if (!message.Contains(log) || !File.Exists(log))
                    throw new Exception("Visible dialog did not point to its real profile log");
                if (ok == IntPtr.Zero) throw new Exception("Missing standard OK button");
                if (!PostMessage(ok, 0x00f5, IntPtr.Zero, IntPtr.Zero))
                    throw new System.ComponentModel.Win32Exception();
                if (!game.WaitForExit(15000) || game.ExitCode != 1)
                    throw new Exception("Expected an orderly failed launch with exit code 1");
                File.Copy(log, Path.Combine(result, "graphics-failure.log"));
            }
            finally
            {
                if (!game.HasExited) game.Kill();
                game.WaitForExit();
                File.WriteAllText(Path.Combine(result,"graphics-failure.stdout.log"),stdout.Result);
                File.WriteAllText(Path.Combine(result,"graphics-failure.stderr.log"),stderr.Result);
            }
        }
        if (Directory.GetFiles(Path.Combine(profile,"logs"),"panic-*.txt").Length != 0)
            throw new Exception("Graphics startup produced a panic report");
        File.WriteAllLines(Path.Combine(result, "graphics-after.tsv"), ProfileSnapshot(profile));
        CheckAbnormalExit(profile);
        Console.WriteLine("Verified graphics failure dialog, fatal log and exit code");
    }
}
