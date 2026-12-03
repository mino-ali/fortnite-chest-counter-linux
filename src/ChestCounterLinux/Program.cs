using System;
using System.Diagnostics;
using System.Text.Json;
using System.Threading;

namespace ChestCounter;

internal static class Program
{
    public static int Main(string[] args)
    {
        if (args.Length >= 2 && args[0] == ReplayWorker.Arg)
        {
            return ReplayWorker.Run(args[1]);
        }

        var once = false;
        var rescan = false;
        var notify = true;
        var jsonMode = false;

        foreach (var arg in args)
        {
            switch (arg)
            {
                case "--once":
                    once = true;
                    break;
                case "--json":
                    jsonMode = true;
                    notify = false;
                    break;
                case "--rescan":
                    rescan = true;
                    break;
                case "--no-notify":
                    notify = false;
                    break;
                case "--help":
                case "-h":
                    PrintHelp();
                    return 0;
            }
        }

        var settings = Settings.Load();
        if (!File.Exists(AppPaths.SettingsFile))
        {
            settings.Save();
        }

        using var done = new ManualResetEventSlim(false);
        var lastNotifiedTotal = -1;

        Console.CancelKeyPress += (_, e) =>
        {
            e.Cancel = true;
            done.Set();
        };

        void Render(CounterSnapshot s)
        {
            if (jsonMode)
            {
                Console.WriteLine(JsonSerializer.Serialize(s));
                Console.Out.Flush();
                return;
            }

            if (once)
            {
                if (s.Ready && s.Pending == 0)
                {
                    PrintSnapshot(s, settings);
                    done.Set();
                }
                return;
            }

            if (notify && s.Ready)
            {
                if (lastNotifiedTotal >= 0 && s.Total > lastNotifiedTotal)
                {
                    var diff = s.Total - lastNotifiedTotal;
                    TryNotify($"Fortnite Chest Counter", $"+{diff} chest{(diff == 1 ? "" : "s")} (Total: {s.Total})");
                }
                lastNotifiedTotal = s.Total;
            }

            if (!Console.IsOutputRedirected)
            {
                Console.Write("\x1b[2J\x1b[H");
            }
            PrintSnapshot(s, settings);
            Console.WriteLine();
            Console.WriteLine("Press [R] to rescan, [Ctrl+C] to quit.");
        }

        ChestTracker? tracker = null;
        var trackerLock = new object();

        void StartTracker(bool forceRescan)
        {
            lock (trackerLock)
            {
                tracker?.Dispose();
                settings = Settings.Load();
                tracker = new ChestTracker(settings);
                tracker.Updated += Render;
                tracker.Start();
                if (forceRescan)
                {
                    tracker.RequestRescan();
                }
            }
        }

        StartTracker(rescan);

        using var settingsWatcher = new FileSystemWatcher(AppPaths.DataFolder, Path.GetFileName(AppPaths.SettingsFile))
        {
            NotifyFilter = NotifyFilters.LastWrite | NotifyFilters.CreationTime | NotifyFilters.FileName,
            EnableRaisingEvents = !once,
        };
        DateTime lastReload = DateTime.MinValue;
        void OnSettingsChanged(object _, FileSystemEventArgs __)
        {
            var now = DateTime.UtcNow;
            if ((now - lastReload).TotalMilliseconds < 300) return;
            lastReload = now;
            Thread.Sleep(100);
            StartTracker(false);
        }
        settingsWatcher.Changed += OnSettingsChanged;
        settingsWatcher.Created += OnSettingsChanged;

        if (once)
        {
            done.Wait(TimeSpan.FromSeconds(60));
            if (!done.IsSet && tracker is not null)
            {
                PrintSnapshot(tracker.Snapshot(), settings);
            }
            tracker?.Dispose();
            return 0;
        }

        if (!Console.IsInputRedirected)
        {
            var keyThread = new Thread(() =>
            {
                while (!done.IsSet)
                {
                    if (Console.KeyAvailable)
                    {
                        var key = Console.ReadKey(intercept: true).Key;
                        if (key == ConsoleKey.R)
                        {
                            lock (trackerLock) { tracker?.RequestRescan(); }
                        }
                        else if (key == ConsoleKey.Q)
                        {
                            done.Set();
                        }
                    }
                    Thread.Sleep(100);
                }
            })
            { IsBackground = true };
            keyThread.Start();
        }

        done.Wait();
        lock (trackerLock) { tracker?.Dispose(); }
        return 0;
    }

    private static void PrintSnapshot(CounterSnapshot s, Settings settings)
    {
        Console.WriteLine("=== Fortnite Chest Counter (Linux) ===");
        Console.WriteLine($"Total Chests : {s.Total}");
        Console.WriteLine($"Today        : {s.Today}");
        var rate = s.LastMatchPerMinute is double r ? $" ({r:0.0}/min)" : "";
        Console.WriteLine($"Last Match   : {s.LastMatch}{rate}");
        Console.WriteLine($"Best Match   : {s.BestMatch}");
        Console.WriteLine($"Matches      : {s.Matches}");
        Console.WriteLine($"Status       : {(s.InMatch ? "In match (recording...)" : s.Pending > 0 ? $"Scanning ({s.Pending} pending)..." : s.Ready ? "Ready" : "Starting...")}");
        if (!string.IsNullOrWhiteSpace(s.Problem))
        {
            Console.WriteLine($"Warning      : {s.Problem}");
        }
        Console.WriteLine($"Demos Folder : {settings.ResolvedDemosFolder}");
        Console.WriteLine($"Data Folder  : {AppPaths.DataFolder}");
    }

    private static void TryNotify(string title, string body)
    {
        try
        {
            using var p = Process.Start(new ProcessStartInfo("notify-send")
            {
                UseShellExecute = false,
                ArgumentList = { title, body },
            });
        }
        catch
        {
            // notify-send is optional
        }
    }

    private static void PrintHelp()
    {
        Console.WriteLine("Usage: fortnite-chest-counter [--once] [--rescan] [--no-notify]");
    }
}
