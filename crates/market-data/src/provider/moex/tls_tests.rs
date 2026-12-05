use std::{io, net::SocketAddr, sync::Arc, time::Duration};

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair, KeyUsagePurpose};
use reqwest::StatusCode;
use rustls::pki_types::PrivatePkcs8KeyDer;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
};
use tokio_rustls::TlsAcceptor;

use super::*;

const ISS_HOST: &str = "iss.moex.com";
const OTHER_HOST: &str = "elsewhere.invalid";
const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
const REDIRECT: &[u8] = b"HTTP/1.1 302 Found\r\nLocation: https://elsewhere.invalid/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

struct TestServer {
    address: SocketAddr,
    root: Certificate,
    task: JoinHandle<io::Result<usize>>,
}

impl TestServer {
    async fn start(
        name: &str,
        expired: bool,
        send_intermediate: bool,
        response: &'static [u8],
        connections: usize,
    ) -> Self {
        let mut ca_params = CertificateParams::default();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        let root =
            CertifiedIssuer::self_signed(ca_params.clone(), KeyPair::generate().unwrap()).unwrap();
        ca_params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "Test intermediate");
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        let issuer =
            CertifiedIssuer::signed_by(ca_params, KeyPair::generate().unwrap(), &root).unwrap();
        let leaf_key = KeyPair::generate().unwrap();
        let mut leaf_params = CertificateParams::new(vec![name.to_string()]).unwrap();
        if expired {
            leaf_params.not_after = rcgen::date_time_ymd(2000, 1, 1);
        }
        let leaf = leaf_params.signed_by(&leaf_key, &issuer).unwrap();
        let mut chain = vec![leaf.der().clone()];
        if send_intermediate {
            chain.push(issuer.der().clone());
        }
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            chain,
            PrivatePkcs8KeyDer::from(leaf_key.serialize_der()).into(),
        )
        .unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        let task = tokio::spawn(async move {
            let mut requests = 0;
            for _ in 0..connections {
                let (socket, _) = listener.accept().await?;
                let Ok(mut stream) = acceptor.accept(socket).await else {
                    continue;
                };
                if stream.read(&mut [0; 1024]).await? == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                stream.write_all(response).await?;
                stream.shutdown().await?;
                requests += 1;
            }
            Ok(requests)
        });

        Self {
            address,
            root: Certificate::from_der(root.der().as_ref()).unwrap(),
            task,
        }
    }

    fn attach(&self, builder: ClientBuilder) -> Client {
        builder
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .resolve(ISS_HOST, self.address)
            .resolve(OTHER_HOST, self.address)
            .build()
            .unwrap()
    }

    fn url(&self) -> String {
        format!("https://{ISS_HOST}:{}/iss/test", self.address.port())
    }

    async fn received_requests(self) -> usize {
        tokio::time::timeout(Duration::from_secs(5), self.task)
            .await
            .expect("test server must finish")
            .unwrap()
            .unwrap()
    }
}

#[test]
fn bundled_root_builds_a_client() {
    client().unwrap();
}

#[test]
fn accepts_only_the_iss_api_origin_and_path() {
    assert_eq!(
        url("securities.json?q=SBER").unwrap().as_str(),
        "https://iss.moex.com/iss/securities.json?q=SBER"
    );
    for outside in [
        "http://iss.moex.com/iss/test",
        "https://iss.moex.com:444/iss/test",
        "//www.moex.com/iss/test",
        "https://iss.moex.com.elsewhere.invalid/iss/test",
        "https://user@iss.moex.com/iss/test",
        "../test",
    ] {
        assert!(url(outside).is_err(), "{outside}");
    }
}

#[tokio::test]
async fn only_the_iss_client_trusts_the_added_root() {
    let server = TestServer::start(ISS_HOST, false, true, OK, 2).await;
    let iss_client = server.attach(client_builder(server.root.clone()));
    assert_eq!(
        iss_client.get(server.url()).send().await.unwrap().status(),
        StatusCode::OK
    );

    let default_client = server.attach(crate::provider::http_client_builder());
    let error = default_client.get(server.url()).send().await.unwrap_err();
    assert!(request_error(error).to_string().contains("UnknownIssuer"));
    assert_eq!(server.received_requests().await, 1);
}

#[tokio::test]
async fn rejects_an_invalid_or_incomplete_server_chain() {
    for (name, expired, send_intermediate, reason) in [
        (OTHER_HOST, false, true, "NotValidForName"),
        (ISS_HOST, true, true, "Expired"),
        (ISS_HOST, false, false, "UnknownIssuer"),
    ] {
        let server = TestServer::start(name, expired, send_intermediate, OK, 1).await;
        let client = server.attach(client_builder(server.root.clone()));
        let error = client.get(server.url()).send().await.unwrap_err();
        let message = request_error(error).to_string();
        assert!(message.contains(reason), "{message}");
        assert_eq!(server.received_requests().await, 0);
    }
}

#[tokio::test]
async fn rejects_plain_http_and_does_not_follow_redirects() {
    let server = TestServer::start(ISS_HOST, false, true, REDIRECT, 1).await;
    let client = server.attach(client_builder(server.root.clone()));
    let plain_url = format!("http://{ISS_HOST}:{}/iss/test", server.address.port());
    assert!(client.get(plain_url).send().await.unwrap_err().is_builder());
    assert_eq!(
        client.get(server.url()).send().await.unwrap().status(),
        StatusCode::FOUND
    );
    assert_eq!(server.received_requests().await, 1);
}
