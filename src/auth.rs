use std::path::PathBuf;

use anyhow::{Context, Result};

const SCOPES: &[&str] = &["https://www.googleapis.com/auth/spreadsheets"];

fn credentials_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("gg")
}

fn client_secret_path() -> PathBuf {
    credentials_dir().join("client_secret.json")
}

fn token_cache_path() -> PathBuf {
    credentials_dir().join("token_cache.json")
}

#[allow(dead_code)]
pub fn is_authenticated() -> bool {
    token_cache_path().exists()
}

pub async fn build_authenticator(
) -> Result<
    yup_oauth2::authenticator::Authenticator<
        hyper_rustls::HttpsConnector<hyper::client::HttpConnector>,
    >,
> {
    let secret_path = client_secret_path();
    if !secret_path.exists() {
        std::fs::create_dir_all(credentials_dir())?;
        anyhow::bail!(
            "No client_secret.json found at {}.\n\
             Download it from Google Cloud Console:\n\
             1. Go to https://console.cloud.google.com/apis/credentials\n\
             2. Create OAuth 2.0 Client ID (Desktop application)\n\
             3. Download JSON and save to {}",
            secret_path.display(),
            secret_path.display()
        );
    }

    let secret = yup_oauth2::read_application_secret(&secret_path)
        .await
        .with_context(|| format!("reading {}", secret_path.display()))?;

    let auth = yup_oauth2::InstalledFlowAuthenticator::builder(
        secret,
        yup_oauth2::InstalledFlowReturnMethod::Interactive,
    )
    .persist_tokens_to_disk(token_cache_path())
    .build()
    .await
    .context("building OAuth authenticator")?;

    Ok(auth)
}

pub async fn login() -> Result<()> {
    let auth = build_authenticator().await?;

    let _token = auth
        .token(SCOPES)
        .await
        .context("failed to obtain access token")?;

    println!(
        "✓ Authenticated successfully. Token cached at {}",
        token_cache_path().display()
    );
    Ok(())
}

pub async fn status() -> Result<()> {
    if token_cache_path().exists() {
        println!(
            "✓ Authenticated (token cache exists at {})",
            token_cache_path().display()
        );
        println!(
            "  Client secret: {}",
            if client_secret_path().exists() {
                "found"
            } else {
                "MISSING"
            }
        );
    } else {
        println!("✗ Not authenticated. Run `gg auth login` to authenticate.");
        if !client_secret_path().exists() {
            println!(
                "  Client secret not found at {}",
                client_secret_path().display()
            );
        }
    }
    Ok(())
}

pub async fn logout() -> Result<()> {
    let token_path = token_cache_path();
    if token_path.exists() {
        std::fs::remove_file(&token_path)?;
        println!("✓ Logged out. Token cache removed.");
    } else {
        println!("Already logged out (no token cache found).");
    }
    Ok(())
}
