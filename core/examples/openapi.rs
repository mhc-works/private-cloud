//! Prints the contract. After a change to the API run in `core/`:
//! `cargo run --example openapi > ../vertrag/openapi.yaml`

fn main() -> Result<(), Box<dyn std::error::Error>> {
    print!("{}", private_cloud_core::api::openapi().to_yaml()?);
    Ok(())
}
