use std::sync::OnceLock;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use tokio::sync::Semaphore;

fn argon2_semaphore() -> &'static Semaphore {
    static SEM: OnceLock<Semaphore> = OnceLock::new();
    SEM.get_or_init(|| {
        let permits = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 16))
            .unwrap_or(8);
        Semaphore::new(permits)
    })
}

pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let hash: PasswordHash = Argon2::default().hash_password(password.as_bytes())?;
    Ok(hash.to_string())
}

pub fn verify_password(password: &str, hash: &str) -> Result<bool, argon2::password_hash::Error> {
    let parsed_hash = PasswordHash::new(hash)?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok())
}

pub async fn hash_password_async(password: String) -> Result<String, argon2::password_hash::Error> {
    let _permit = argon2_semaphore()
        .acquire()
        .await
        .expect("argon2 semaphore never closed");
    tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|_| argon2::password_hash::Error::Algorithm)?
}

pub async fn verify_password_async(
    password: String,
    hash: String,
) -> Result<bool, argon2::password_hash::Error> {
    let _permit = argon2_semaphore()
        .acquire()
        .await
        .expect("argon2 semaphore never closed");
    tokio::task::spawn_blocking(move || verify_password(&password, &hash))
        .await
        .map_err(|_| argon2::password_hash::Error::Algorithm)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_verify() {
        let password = "my-secure-password-123!";
        let hash = hash_password(password).unwrap();

        assert!(verify_password(password, &hash).unwrap());
        assert!(!verify_password("wrong-password", &hash).unwrap());
    }

    #[test]
    fn different_salts_produce_different_hashes() {
        let password = "same-password";
        let hash1 = hash_password(password).unwrap();
        let hash2 = hash_password(password).unwrap();
        assert_ne!(hash1, hash2);
    }
}
