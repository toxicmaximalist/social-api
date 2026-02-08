use anyhow::Result;

#[tokio::main]
async fn main() -> Result<()> {
    social_api::run().await
}
