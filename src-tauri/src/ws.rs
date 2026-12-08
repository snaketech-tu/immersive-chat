//! One chat websocket: connect with a time limit, send, and read data frames while keeping
//! the connection alive. Waking the PC from sleep ends the read with `End::Now`, since a
//! socket that slept is usually dead without knowing it.

use crate::platforms::End;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio::time::Interval;
use tokio_tungstenite::tungstenite::{Error, Message as Ws};

pub type WsStream = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// A data frame.
pub enum Data {
    Text(String),
    Binary(Vec<u8>),
}

/// Ping every so often; give up after `misses` pings in a row without any frame in between.
struct Beat {
    every: Interval,
    ping: Ws,
    misses: u32,
    unanswered: u32,
}

pub struct Socket {
    name: &'static str,
    write: SplitSink<WsStream, Ws>,
    read: SplitStream<WsStream>,
    wake: Receiver<()>,
    beat: Option<Beat>,
    /// The close code the server sent, if it closed the connection.
    pub close_code: Option<u16>,
}

enum Got {
    Frame(Option<Result<Ws, Error>>),
    Beat,
    Woke,
}

/// Open a WebSocket, giving up after 15 s. Without the limit a connection attempt on a
/// half-dead network (captive portal, VPN going down) can hang for minutes.
pub async fn connect(url: &str, headers: &[(&'static str, &str)]) -> Result<WsStream, String> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::http::HeaderValue;
    let mut req = url.into_client_request().map_err(|e| e.to_string())?;
    for (name, value) in headers {
        req.headers_mut().insert(*name, HeaderValue::from_str(value).map_err(|e| e.to_string())?);
    }
    match tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(req)).await {
        Ok(Ok((ws, _))) => Ok(ws),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("connection timed out".into()),
    }
}

async fn tick(beat: &mut Option<Beat>) {
    match beat {
        Some(b) => {
            b.every.tick().await;
        }
        None => std::future::pending().await,
    }
}

impl Socket {
    /// Connect; a failure is logged under `name` and ends the session as lost.
    pub async fn open(name: &'static str, url: &str, headers: &[(&'static str, &str)]) -> Result<Socket, End> {
        let wake = crate::power::subscribe();
        let ws = connect(url, headers).await.map_err(|e| {
            log::warn!("{name}: {e}");
            End::Lost
        })?;
        let (write, read) = ws.split();
        Ok(Socket { name, write, read, wake, beat: None, close_code: None })
    }

    /// Send `ping` every `every` (the first one after `every`).
    pub fn keepalive(&mut self, every: Duration, ping: Ws, misses: u32) {
        let every = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
        self.beat = Some(Beat { every, ping, misses, unanswered: 0 });
    }

    pub async fn send(&mut self, m: Ws) -> Result<(), End> {
        self.write.send(m).await.map_err(|e| {
            log::warn!("{}: {e}", self.name);
            End::Lost
        })
    }

    pub async fn text(&mut self, s: impl Into<String>) -> Result<(), End> {
        self.send(Ws::Text(s.into().into())).await
    }

    pub async fn binary(&mut self, b: Vec<u8>) -> Result<(), End> {
        self.send(Ws::Binary(b.into())).await
    }

    /// The next data frame. Answers pings itself; ends when the socket closes, stays silent
    /// through the pings, or the PC wakes up.
    pub async fn next(&mut self) -> Result<Data, End> {
        loop {
            let got = tokio::select! {
                f = self.read.next() => Got::Frame(f),
                () = tick(&mut self.beat) => Got::Beat,
                Ok(()) = self.wake.recv() => Got::Woke,
            };
            match got {
                Got::Frame(Some(Ok(Ws::Text(t)))) => return Ok(self.fresh(Data::Text(t.to_string()))),
                Got::Frame(Some(Ok(Ws::Binary(b)))) => return Ok(self.fresh(Data::Binary(b.to_vec()))),
                Got::Frame(Some(Ok(Ws::Close(c)))) => {
                    self.close_code = c.map(|c| u16::from(c.code));
                    return Err(End::Lost);
                }
                Got::Frame(Some(Err(_)) | None) => return Err(End::Lost),
                Got::Frame(Some(Ok(_))) => {}
                Got::Beat => self.ping().await?,
                Got::Woke => return Err(End::Now),
            }
        }
    }

    fn fresh(&mut self, d: Data) -> Data {
        if let Some(b) = &mut self.beat {
            b.unanswered = 0;
        }
        d
    }

    async fn ping(&mut self) -> Result<(), End> {
        let Some(b) = &mut self.beat else { return Ok(()) };
        b.unanswered += 1;
        if b.unanswered > b.misses {
            log::warn!("{}: no answer to the keepalive, reconnecting", self.name);
            return Err(End::Lost);
        }
        let ping = b.ping.clone();
        // A failed ping shows up as a broken read right after.
        let _ = self.write.send(ping).await;
        Ok(())
    }
}
