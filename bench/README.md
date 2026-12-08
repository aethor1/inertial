# Browser benchmarks

Run from the repo root in Windows PowerShell 5.1. Chrome and Edge are detected automatically; missing targets are recorded and skipped. Close Inertial first. The harness never builds it.

```powershell
.\bench\bench.ps1 -InertialExe C:\path\to\inertial-browser.exe
```

The CLI defaults to `bin\inertial.exe` next to the browser (the packaged layout), else sibling `inertial.exe`; override with `-InertialCli`. Browser overrides are `-ChromeExe` and `-EdgeExe`.

Preview detection and planned cases without launching browsers:

```powershell
.\bench\bench.ps1 -DryRun -Targets Chrome -Tabs 10 -IdleSeconds 20 -StartRuns 1
```

Short validation run:

```powershell
.\bench\bench.ps1 -Targets Chrome -Tabs 10 -IdleSeconds 20 -StartRuns 1
```

Your own tab list (one URL per line, `#` comments and blank lines ignored, http or https):

```powershell
.\bench\bench.ps1 -InertialExe C:\path\to\inertial-browser.exe -UrlFile $env:USERPROFILE\inertial-tabs.txt -Tabs 50,All
```

`-Tabs All` opens every URL in the file. The 150-URL / 15-per-host / https-only checks apply only to the default `bench/urls.txt`; any other file only needs valid http(s) URLs and at least as many lines as the largest `-Tabs` value. Keep a private tab list outside the repo (for example in your user profile) and never commit or upload it. Results record only its URL count, host count and SHA256, not its path or contents.

Defaults: `-UrlFile bench/urls.txt -Targets Inertial,Chrome,Edge -Tabs 10,50,150 -StartRuns 3 -IdleSeconds 60 -SleepSettleSeconds 300`. Load settling defaults to `30 + N/2` seconds per tab count; set `-SettleSeconds` to override. Sleep cases add another idle measurement after the extra settle. Keep the machine otherwise idle and power conditions consistent. Fresh profiles do not clear Windows disk caches.

Results append to `bench/results/yyyy-MM-dd.md` and the table prints to the console. Profiles and launched process trees are cleaned in `finally`, including on normal Ctrl+C cancellation; forcibly terminating PowerShell bypasses cleanup. Leave the fixed URL list unchanged when comparing runs.

## macOS

`bench/bench.sh` is the macOS counterpart. It needs the packaged app (a DMG from `scripts/package-mac.sh`, or an installed `Inertial.app`) because it drives tabs through the bundled agent CLI, and it compares against Chrome. Safari is not included: it cannot run with a fresh profile and its web processes are shared with other apps, so compare it by hand in Activity Monitor if needed.

```bash
bench/bench.sh --dry-run --tabs 10,50
bench/bench.sh --tabs 10,50 --idle-seconds 60
bench/bench.sh --app /Applications/Inertial.app --url-file ~/inertial-tabs.txt --tabs 50,All
```

Results append to `bench/results/<date>-macos.md`. Memory is the sum of per-process physical footprint (the Activity Monitor figure), CPU is per-process %CPU summed over the idle window (one core = 100), and idle wakeups come from `top`. Private URL files are recorded only by count, host count and SHA256.

