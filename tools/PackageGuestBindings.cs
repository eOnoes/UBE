using System;
using System.Diagnostics;
using System.IO;
using System.Threading;

internal static partial class PackageGuestWindow
{
    private static void SelectSaveBinding(Process game, ManualResetEventSlim opened)
    {
        OpenMenu(game, opened);
        Press(game, 0x09); // Controls tab
        // Registered game actions are ordered by context and action ID.
        for (int i = 0; i < 3; i++) Press(game, 0x28, 65); // doors, load, loot, save
    }

    private static void CheckBindings(Process game, string phase, ManualResetEventSlim opened,
        ManualResetEventSlim applied, ManualResetEventSlim cancelled,
        ManualResetEventSlim saved, ManualResetEventSlim frame)
    {
        const uint right = 0x27, left = 0x25, enter = 0x0d, escape = 0x1b;
        const uint setKey = 0x4b, controller = 0x47, p = 0x50, u = 0x55, f6 = 0x75;
        string profile = Path.Combine(Environment.GetEnvironmentVariable("APPDATA"), @"ube-examples\persistence\settings.toml");
        if (phase == "bindings-first")
        {
            OpenMenu(game, opened);
            Press(game, enter);
            Wait(game, () => applied.IsSet, "saved default input map", 10);
            File.Copy(profile, @"C:\Results\bindings-original.toml");
            SelectSaveBinding(game, opened);
            Press(game, setKey); Press(game, p); Press(game, escape);
            Wait(game, () => cancelled.IsSet, "discarded draft binding", 10);
            if (!System.Linq.Enumerable.SequenceEqual(File.ReadAllBytes(profile),
                    File.ReadAllBytes(@"C:\Results\bindings-original.toml")))
                throw new Exception("Cancel altered the binding profile");
            saved.Reset(); Press(game, f6);
            Wait(game, () => saved.IsSet, "original F6 saves after Cancel", 15);

            SelectSaveBinding(game, opened);
            foreach (uint key in new uint[] {
                setKey, p, right, setKey, u,
                right, controller, right, right, right, enter, // West
                right, controller, left, enter                 // Right trigger, positive
            }) Press(game, key, 65);
            applied.Reset(); Press(game, enter);
            Wait(game, () => applied.IsSet, "saved remapped controls", 10);
        }
        File.Copy(profile, Path.Combine(@"C:\Results", phase + ".toml"));
        saved.Reset(); Press(game, f6);
        for (int i = 0; i < 3; i++) {
            frame.Reset();
            Wait(game, () => frame.IsSet, "gameplay frame after obsolete key", 10);
        }
        if (saved.IsSet) throw new Exception("The replaced F6 still saved");
        foreach (uint key in new uint[] {p,u}) {
            saved.Reset(); Press(game, key);
            Wait(game, () => saved.IsSet, "new key saved the running game", 15);
        }
    }
}
