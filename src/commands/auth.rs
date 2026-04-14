use anyhow::Result;

pub async fn login() -> Result<()> {
    crate::auth::login().await
}

pub async fn status() -> Result<()> {
    crate::auth::status().await
}

pub async fn logout() -> Result<()> {
    crate::auth::logout().await
}
