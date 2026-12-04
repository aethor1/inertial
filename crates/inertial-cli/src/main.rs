use clap::Parser;

fn main() {
    let cli = inertial_cli::Cli::parse();
    let result =
        inertial_cli::Config::from_env().and_then(|config| inertial_cli::execute(&cli, &config));
    match result {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
        }
        Err(error) => {
            eprintln!("{}", error.split_whitespace().collect::<Vec<_>>().join(" "));
            std::process::exit(1);
        }
    }
}
