use bash_exporter::app;
use bash_exporter::config::{Config, ParseResult};

fn main() {
    match Config::from_env() {
        Ok(ParseResult::Help(help_text)) => {
            println!("{help_text}");
        }
        Ok(ParseResult::Config(config)) => {
            if let Err(error) = app::run(config) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    }
}
