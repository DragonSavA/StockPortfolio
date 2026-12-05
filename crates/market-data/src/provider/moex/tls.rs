use std::{error::Error, io};

use reqwest::{redirect, Certificate, Client, ClientBuilder, Url};

use super::PROVIDER_ID;
use crate::errors::MarketDataError;

const ISS_BASE_URL: &str = "https://iss.moex.com/iss/";
// Published in the TLSCC certificate viewer and provided by the Ministry
// through https://www.gosuslugi.ru/crt. SHA-256 of the certificate DER:
// d26d2d0231b7c39f92cc738512ba54103519e4405d68b5bd703e9788ca8ecf31
const ISS_ROOT: &[u8] = include_bytes!("russian-trusted-root-ca.pem");

pub(super) fn client() -> Result<Client, reqwest::Error> {
    client_builder(Certificate::from_pem(ISS_ROOT)?).build()
}

fn client_builder(root: Certificate) -> ClientBuilder {
    // Reqwest 0.13 appends explicit roots to the Mozilla set already in
    // this builder. It will validate the host and the full presented chain.
    crate::provider::http_client_builder()
        .tls_certs_only([root])
        .https_only(true)
        .redirect(redirect::Policy::none())
}

pub(super) fn url(path_and_query: &str) -> Result<Url, MarketDataError> {
    let base = Url::parse(ISS_BASE_URL).expect("the constant ISS base URL is valid");
    match base.join(path_and_query) {
        Ok(url)
            if url.origin() == base.origin()
                && url.path().starts_with(base.path())
                && url.username().is_empty()
                && url.password().is_none() =>
        {
            Ok(url)
        }
        _ => Err(MarketDataError::ProviderError {
            provider: PROVIDER_ID.to_string(),
            message: "Request URL is outside the MOEX ISS API".to_string(),
        }),
    }
}

pub(super) fn request_error(error: reqwest::Error) -> MarketDataError {
    if error.is_timeout() {
        return MarketDataError::Timeout {
            provider: PROVIDER_ID.to_string(),
        };
    }

    let mut source = error.source();
    while let Some(cause) = source {
        if let Some(rustls::Error::InvalidCertificate(cert_error)) =
            cause.downcast_ref::<rustls::Error>()
        {
            let message = format!("ISS TLS certificate verification failed: {cert_error:?}");
            log::warn!("MOEX {message}");
            return MarketDataError::ProviderError {
                provider: PROVIDER_ID.to_string(),
                message,
            };
        }
        // Tokio's TLS connector wraps the rustls error in an io::Error,
        // whose source() can skip the wrapped value itself.
        source = cause
            .downcast_ref::<io::Error>()
            .and_then(io::Error::get_ref)
            .map(|inner| inner as &(dyn Error + 'static))
            .or_else(|| cause.source());
    }

    MarketDataError::ProviderError {
        provider: PROVIDER_ID.to_string(),
        message: format!("HTTP request failed: {}", error.without_url()),
    }
}

#[cfg(test)]
#[path = "tls_tests.rs"]
mod tests;
