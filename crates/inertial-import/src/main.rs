use inertial_import::{list_extensions, profiles, run, Result};
use std::{env, path::PathBuf, process::Command};

struct Args {
    command: String,
    user_data: Option<PathBuf>,
    profile: Option<String>,
    include_builtin: bool,
    only: Option<Vec<String>>,
}

fn parse_args(mut values: impl Iterator<Item = String>) -> Result<Args> {
    let command = values
        .next()
        .ok_or("usage: inertial-import profiles|list|run [options]")?;
    if !matches!(command.as_str(), "profiles" | "list" | "run") {
        return Err(format!("unknown command: {command}").into());
    }
    let mut args = Args {
        command,
        user_data: None,
        profile: None,
        include_builtin: false,
        only: None,
    };
    while let Some(flag) = values.next() {
        match flag.as_str() {
            "--user-data" | "--profile" | "--only" => {
                let value = values
                    .next()
                    .filter(|value| !value.starts_with("--") && !value.is_empty())
                    .ok_or_else(|| format!("{flag} requires a value"))?;
                match flag.as_str() {
                    "--user-data" => args.user_data = Some(PathBuf::from(value)),
                    "--profile" => args.profile = Some(value),
                    _ => {
                        let ids: Vec<_> = value.split(',').map(|id| id.trim().to_owned()).collect();
                        if ids.iter().any(String::is_empty) {
                            return Err("--only requires a comma-separated list of ids".into());
                        }
                        args.only = Some(ids);
                    }
                }
            }
            "--include-builtin" => args.include_builtin = true,
            _ => return Err(format!("unknown argument: {flag}").into()),
        }
    }
    if args.command == "profiles"
        && (args.profile.is_some() || args.include_builtin || args.only.is_some())
    {
        return Err("profiles accepts only --user-data".into());
    }
    if args.command != "profiles" && args.profile.is_none() {
        return Err("--profile is required for list and run".into());
    }
    if args.command != "run" && args.only.is_some() {
        return Err("--only is supported only by run".into());
    }
    Ok(args)
}

fn parse_forcelist(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            fields.find(|field| field.starts_with("REG_"))?;
            let id = fields.next()?.split(';').next()?.trim();
            (!id.is_empty()).then(|| id.to_owned())
        })
        .collect()
}

fn forcelist() -> Result<Vec<String>> {
    let mut ids = Vec::new();
    for hive in ["HKLM", "HKCU"] {
        let key = format!("{hive}\\Software\\Policies\\Google\\Chrome\\ExtensionInstallForcelist");
        let output = Command::new("reg")
            .args(["query", &key])
            .output()
            .map_err(|error| format!("failed to query Chrome extension policy: {error}"))?;
        if output.status.success() {
            ids.extend(parse_forcelist(&String::from_utf8_lossy(&output.stdout)));
        }
    }
    ids.sort();
    ids.dedup();
    Ok(ids)
}

fn local_app_data() -> Result<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "LOCALAPPDATA is not set; pass --user-data for the Chrome directory".into())
}

fn execute() -> Result<()> {
    let args = parse_args(env::args().skip(1))?;
    let user_data = match args.user_data {
        Some(path) => path,
        None => local_app_data()?.join("Google/Chrome/User Data"),
    };
    if args.command == "profiles" {
        for profile in profiles(&user_data)? {
            println!("{}\t{}", profile.dir, profile.name);
        }
        return Ok(());
    }
    let profile = args.profile.as_deref().ok_or("--profile is required")?;
    let policy = forcelist()?;
    if args.command == "list" {
        let listing = list_extensions(&user_data, profile, args.include_builtin, &policy)?;
        for extension in listing.extensions {
            println!(
                "{}  {}  {}  {}  mv{}  {}  perms: {}",
                extension.id,
                if extension.enabled {
                    "enabled"
                } else {
                    "disabled"
                },
                extension.name,
                extension.version,
                extension.manifest_version,
                extension.location,
                extension.permissions.join(",")
            );
        }
        println!("skipped:");
        for extension in listing.skipped {
            println!("{}  {}  {}", extension.id, extension.name, extension.reason);
        }
    } else {
        let output = match env::var_os("INERTIAL_DATA_DIR") {
            Some(path) => PathBuf::from(path),
            None => local_app_data()?.join("Inertial"),
        };
        for extension in run(
            &user_data,
            profile,
            &output,
            args.include_builtin,
            &policy,
            args.only.as_deref(),
        )? {
            println!(
                "copied {}  {}  {}",
                extension.id,
                extension.name,
                extension.path.display()
            );
        }
        println!(
            "bookmarks: {}",
            output.join("import/bookmarks.json").display()
        );
    }
    Ok(())
}

fn main() {
    if let Err(error) = execute() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(values: &[&str]) -> Result<Args> {
        parse_args(values.iter().map(|value| (*value).to_owned()))
    }

    #[test]
    fn parses_run_options_and_rejects_invalid_combinations() {
        let args = parse(&[
            "run",
            "--profile",
            "Profile 2",
            "--user-data",
            "C:/fake Chrome",
            "--only",
            "abc, def",
            "--include-builtin",
        ])
        .unwrap();
        assert_eq!(args.profile.as_deref(), Some("Profile 2"));
        assert_eq!(args.user_data, Some(PathBuf::from("C:/fake Chrome")));
        assert_eq!(args.only, Some(vec!["abc".into(), "def".into()]));
        assert!(args.include_builtin);
        assert!(parse(&["list"]).is_err());
        assert!(parse(&["profiles", "--include-builtin"]).is_err());
        assert!(parse(&["list", "--profile", "Default", "--only", "abc"]).is_err());
        assert!(parse(&["run", "--profile", "Default", "--only", "abc,"]).is_err());
        assert!(parse(&["run", "--profile", "--include-builtin"]).is_err());
        assert!(parse(&["profiles", "--unknown"]).is_err());
    }

    #[test]
    fn parses_registry_values_with_and_without_update_urls() {
        assert_eq!(
            parse_forcelist("HKEY_LOCAL_MACHINE\\Software\\Policies\n    1    REG_SZ    abc;https://example.com/update\n    2    REG_SZ    def\n    3    REG_SZ    ;\n"),
            vec!["abc", "def"]
        );
        assert!(parse_forcelist(
            "ERROR: The system was unable to find the specified registry key or value."
        )
        .is_empty());
    }
}
