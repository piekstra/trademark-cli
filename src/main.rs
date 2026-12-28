use trademark_cli::cli::Cli;

fn main() {
    let cli: Cli = pk_cli_core::args::parse();
    let json = cli.common.json;
    match trademark_cli::commands::run(cli) {
        Ok(code) => std::process::exit(code),
        Err(e) => std::process::exit(pk_cli_core::output::fail(&e, json)),
    }
}
