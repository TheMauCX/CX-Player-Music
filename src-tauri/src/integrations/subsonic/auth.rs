//! Autenticación de la API Subsonic: token `t = md5(contraseña + s)` con *salt* `s`, o
//! contraseña `p` (en claro o `enc:<hex>`) por compatibilidad con clientes antiguos.
//!
//! Todas las comparaciones de secretos se hacen en tiempo constante.

use md5::{Digest, Md5};

use super::http::Params;

/// Credenciales vigentes del servidor (la contraseña procede de `keyring`; solo vive en memoria).
#[derive(Clone)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Nunca se imprime la contraseña.
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .field("password", &"***")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthResult {
    Ok,
    /// Faltan `u` o `t`+`s`/`p` (código Subsonic 10).
    Missing,
    /// Usuario o contraseña incorrectos (código Subsonic 40).
    Wrong,
}

/// Comparación en tiempo constante respecto al contenido (la longitud sí se revela).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Token Subsonic: `md5(contraseña + salt)` en hexadecimal minúsculo.
pub fn token_for(password: &str, salt: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(password.as_bytes());
    hasher.update(salt.as_bytes());
    to_hex(&hasher.finalize())
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Comprueba la autenticación de una petición.
pub fn check(creds: &Credentials, params: &Params) -> AuthResult {
    let Some(user) = params.get("u") else {
        return AuthResult::Missing;
    };
    let user_ok = ct_eq(user.as_bytes(), creds.username.as_bytes());

    let pass_ok = match (params.get("t"), params.get("s"), params.get("p")) {
        (Some(token), Some(salt), _) if !token.is_empty() && !salt.is_empty() => {
            let expected = token_for(&creds.password, salt);
            ct_eq(token.to_ascii_lowercase().as_bytes(), expected.as_bytes())
        }
        (_, _, Some(p)) if !p.is_empty() => {
            let given = match p.strip_prefix("enc:") {
                Some(hex) => decode_hex(hex),
                None => Some(p.as_bytes().to_vec()),
            };
            given.is_some_and(|g| ct_eq(&g, creds.password.as_bytes()))
        }
        _ => return AuthResult::Missing,
    };

    if user_ok && pass_ok {
        AuthResult::Ok
    } else {
        AuthResult::Wrong
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(pairs: &[(&str, &str)]) -> Params {
        Params(
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
        )
    }

    fn creds() -> Credentials {
        Credentials {
            username: "cx".to_string(),
            password: "sesame".to_string(),
        }
    }

    #[test]
    fn token_matches_spec_example() {
        // Ejemplo de la documentación de la API Subsonic.
        assert_eq!(
            token_for("sesame", "c19b2d"),
            "26719a1196d2a940705a59634eb18eab"
        );
    }

    #[test]
    fn checks_token_password_and_missing() {
        let c = creds();
        let t = token_for("sesame", "abc123");
        assert_eq!(
            check(&c, &params(&[("u", "cx"), ("t", &t), ("s", "abc123")])),
            AuthResult::Ok
        );
        assert_eq!(
            check(
                &c,
                &params(&[("u", "cx"), ("t", &t.to_uppercase()), ("s", "abc123")])
            ),
            AuthResult::Ok
        );
        assert_eq!(
            check(&c, &params(&[("u", "cx"), ("t", &t), ("s", "otro")])),
            AuthResult::Wrong
        );
        assert_eq!(
            check(&c, &params(&[("u", "otro"), ("t", &t), ("s", "abc123")])),
            AuthResult::Wrong
        );
        assert_eq!(
            check(&c, &params(&[("u", "cx"), ("p", "sesame")])),
            AuthResult::Ok
        );
        assert_eq!(
            check(&c, &params(&[("u", "cx"), ("p", "enc:736573616d65")])),
            AuthResult::Ok
        );
        assert_eq!(
            check(&c, &params(&[("u", "cx"), ("p", "enc:zz")])),
            AuthResult::Wrong
        );
        assert_eq!(check(&c, &params(&[("u", "cx")])), AuthResult::Missing);
        assert_eq!(check(&c, &params(&[("p", "sesame")])), AuthResult::Missing);
        assert!(!format!("{c:?}").contains("sesame"));
    }
}
