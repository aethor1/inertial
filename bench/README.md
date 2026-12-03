# Browser benchmarks

Run from the repo root in Windows PowerShell 5.1. Chrome and Edge are detected automatically; missing targets are recorded and skipped. Close Inertial first. The harness never builds it.

```powershell
.\bench\bench.ps1 -InertialExe C:\path\to\inertial-browser.exe
```

The CLI defaults to sibling `inertial.exe`; override with `-InertialCli`. Browser overrides are `-ChromeExe` and `-EdgeExe`.

Preview detection and planned cases without launching browsers:

```powershell
.\bench\bench.ps1 -DryRun -Targets Chrome -Tabs 10 -IdleSeconds 20 -StartRuns 1
```

Short validation run:

```powershell
.\bench\bench.ps1 -Targets Chrome -Tabs 10 -IdleSeconds 20 -StartRuns 1
```

Defaults: `-Targets Inertial,Chrome,Edge -Tabs 10,50,150 -StartRuns 3 -IdleSeconds 60 -SleepSettleSeconds 300`. Load settling defaults to `30 + N/2` seconds per tab count; set `-SettleSeconds` to override. Sleep cases add another idle measurement after the extra settle. Keep the machine otherwise idle and power conditions consistent. Fresh profiles do not clear Windows disk caches.

Results append to `bench/results/yyyy-MM-dd.md` and the table prints to the console. Profiles and launched process trees are cleaned in `finally`, including on normal Ctrl+C cancellation; forcibly terminating PowerShell bypasses cleanup. Leave the fixed URL list unchanged when comparing runs.
