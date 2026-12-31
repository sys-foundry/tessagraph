//! TLS with OpenSSL. This copy of the library leaves out the upstream Rustls module: it needs
//! Rustls 0.20, which has known flaws, and Tessagraph uses neither of them.

#[cfg(feature = "ssl-openssl")]
pub(crate) mod openssl;
#[cfg(feature = "ssl-openssl")]
pub(crate) use self::openssl::OpenSslContext as SslContextImpl;
#[cfg(feature = "ssl-openssl")]
pub(crate) use self::openssl::SplitOpenSslStream as SslStream;
