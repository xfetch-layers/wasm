use std::io::Read;

use xfetch_layer_api::{write_layer_description, write_layer_response};
use xfetch_wasm_runtime::layer::{self, Reply};
use xfetch_wasm_runtime::provider;

fn main() {
    let mut input = String::new();
    if let Err(err) = std::io::stdin().read_to_string(&mut input) {
        eprintln!("failed to read request: {}", err);
        std::process::exit(1);
    }

    if provider::is_provider_request(&input) {
        println!("{}", provider::handle(&input));
        return;
    }

    match layer::handle(&input) {
        Ok(Reply::Response(response)) => {
            if let Err(err) = write_layer_response(&response) {
                eprintln!("{}", err);
                std::process::exit(1);
            }
            if response.exit_code != 0 {
                std::process::exit(response.exit_code);
            }
        }
        Ok(Reply::Description(description)) => {
            if let Err(err) = write_layer_description(&description) {
                eprintln!("{}", err);
                std::process::exit(1);
            }
        }
        Err(err) => {
            let response = xfetch_layer_api::LayerResponse {
                exit_code: 2,
                stderr: err,
                ..xfetch_layer_api::LayerResponse::default()
            };
            let _ = write_layer_response(&response);
            std::process::exit(2);
        }
    }
}
