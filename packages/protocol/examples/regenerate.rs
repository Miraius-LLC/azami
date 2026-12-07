#[path = "../codegen.rs"]
mod codegen;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    codegen::generate(&codegen::checked_in_dir())
}
