use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    private_cloud_core::command::run(std::env::args().skip(1)).await
}
