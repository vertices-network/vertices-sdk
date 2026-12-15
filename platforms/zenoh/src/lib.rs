#![no_std]
#![forbid(unsafe_code)]
//! Single-node temperature demo over a direct Zenoh session.
//! The application supplies the link manager, session driver and time source.
use vertices_core::batch::MAX_EVIDENCE_BYTES;
use zenoh_nostd::{platform::ZLinkManager, session::*};

pub const KEY: &str = "vertices/demo/temperature/v1";
pub const WIDTH: usize = 8;
const MAX_PAYLOAD: usize = 16;
const MAX_URI: usize = 128;
const MAX_FRAME: usize = 5 + WIDTH * (18 + MAX_PAYLOAD + MAX_URI) + MAX_EVIDENCE_BYTES;

/// Fixed storage for one direct TCP peer. Leave headroom for Zenoh framing.
pub struct Config<M: ZLinkManager>(pub TransportLinkManager<M>);

impl<M: ZLinkManager> ZSessionConfig for Config<M> {
    type LinkManager = M;
    type Buff = [u8; 6144];
    type SubCallbacks<'a> = FixedCapacitySubCallbacks<'a, 2>;
    type GetCallbacks<'a> = FixedCapacityGetCallbacks<'a, 2>;
    type QueryableCallbacks<'a, 'r>
        = FixedCapacityQueryableCallbacks<'a, 'r, Self, 2>
    where
        Self: 'r,
        'r: 'a;

    fn transports(&self) -> &TransportLinkManager<M> {
        &self.0
    }
    fn buff(&self) -> Self::Buff {
        [0; 6144]
    }
}

/// Original disclosure bytes. Codec 1/1 is decimal Celsius in this demo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample<'a> {
    pub seq: u64,
    pub time: u64,
    pub payload: &'a str,
    pub uri: &'a str,
}

impl Sample<'_> {
    fn valid(&self) -> bool {
        // JavaScript must be able to display identifiers and timestamps exactly.
        (1..=9_007_199_254_740_991).contains(&self.seq)
            && (1..=253_402_300_799).contains(&self.time)
            && self.payload.len() <= MAX_PAYLOAD
            && self.uri.len() <= MAX_URI
            && self
                .payload
                .parse::<f32>()
                .is_ok_and(|v| (-273.15..=1000.).contains(&v))
    }
}

/// Zero count denotes a single provisional reading. A signed frame includes
/// every disclosure so late subscribers need no history to authenticate it.
pub struct Frame(heapless::Vec<u8, MAX_FRAME>);

impl Frame {
    pub fn encode(uptime: u32, rows: &[Sample<'_>], evidence: &[u8]) -> Option<Self> {
        if !(1..=WIDTH).contains(&rows.len())
            || evidence.len() > MAX_EVIDENCE_BYTES
            || (evidence.is_empty() && rows.len() != 1)
        {
            return None;
        }
        let mut bytes = heapless::Vec::new();
        bytes
            .push(if evidence.is_empty() {
                0
            } else {
                rows.len() as u8
            })
            .ok()?;
        bytes.extend_from_slice(&uptime.to_be_bytes()).ok()?;
        for row in rows {
            if !row.valid() {
                return None;
            }
            bytes.extend_from_slice(&row.seq.to_be_bytes()).ok()?;
            bytes.extend_from_slice(&row.time.to_be_bytes()).ok()?;
            for field in [row.payload, row.uri] {
                bytes.push(field.len() as u8).ok()?;
                bytes.extend_from_slice(field.as_bytes()).ok()?;
            }
        }
        bytes.extend_from_slice(evidence).ok()?;
        Some(Self(bytes))
    }

    /// Drive session.run() concurrently. Publication does not acknowledge storage.
    pub async fn publish<M: ZLinkManager>(
        &self,
        session: &Session<'_, '_, Config<M>>,
    ) -> Result<(), Error> {
        session
            .put(zenoh::keyexpr::new(KEY)?, self.0.as_slice())
            .finish()
            .await?;
        Ok(())
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

pub struct Message<'a> {
    pub uptime: u32,
    pub rows: heapless::Vec<Sample<'a>, WIDTH>,
    pub evidence: &'a [u8],
}

impl<'a> Message<'a> {
    pub fn decode(mut bytes: &'a [u8]) -> Option<Self> {
        fn string<'b>(input: &mut &'b [u8]) -> Option<&'b str> {
            let n = usize::from(*input.split_off_first()?);
            core::str::from_utf8(input.split_off(..n)?).ok()
        }
        let count = usize::from(*bytes.split_off_first()?);
        if count > WIDTH {
            return None;
        }
        let uptime = u32::from_be_bytes(bytes.split_off(..4)?.try_into().ok()?);
        let mut rows = heapless::Vec::new();
        for _ in 0..count.max(1) {
            let row = Sample {
                seq: u64::from_be_bytes(bytes.split_off(..8)?.try_into().ok()?),
                time: u64::from_be_bytes(bytes.split_off(..8)?.try_into().ok()?),
                payload: string(&mut bytes)?,
                uri: string(&mut bytes)?,
            };
            if !row.valid() {
                return None;
            }
            rows.push(row).ok()?;
        }
        if (count == 0) != bytes.is_empty() || bytes.len() > MAX_EVIDENCE_BYTES {
            return None;
        }
        Some(Self {
            uptime,
            rows,
            evidence: bytes,
        })
    }
}

/// Wi-Fi/Ethernet adapter with one TCP socket. Construct with the running
/// Embassy network stack. The board owns Wi-Fi, randomness and time drivers.
#[cfg(target_os = "none")]
pub type WifiLink<'a> = zenoh_embassy::EmbassyLinkManager<'a, 6144, 1>;

/// Serve one direct subscriber. Call again after disconnect. The application
/// supplies a cancellation-safe frame source, e.g. an Embassy channel receiver.
/// Acquisition and durable delivery must continue independently of this tap.
pub async fn serve_once<M: ZLinkManager>(
    config: &Config<M>,
    address: &str,
    mut next: impl AsyncFnMut() -> Frame,
) -> Result<(), Error> {
    use embassy_futures::select::{Either, select};
    let mut link = config
        .transports()
        .listen(Endpoint::try_from(address)?, config.buff())
        .await?;
    let session = Session::<Config<M>>::new(&mut link);
    let send = async {
        loop {
            next().await.publish(&session).await?;
        }
    };
    match select(session.run(), send).await {
        Either::First(result) => Ok(result?),
        Either::Second(result) => result,
    }
}

/// Embassy task body for one TCP session. Queue owned frames from the sensor
/// task with try_send so a disconnected viewer cannot block the journal.
#[cfg(target_os = "none")]
pub async fn serve_wifi(
    config: &Config<WifiLink<'_>>,
    frames: embassy_sync::channel::DynamicReceiver<'_, Frame>,
) -> Result<(), Error> {
    serve_once(config, "tcp/0.0.0.0:7447", async || frames.receive().await).await
}
