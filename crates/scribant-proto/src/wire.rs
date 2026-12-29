//! Cap'n Proto RPC over WebSocket binary frames (spec 5.5, decision 0003): one packed message
//! per frame, at most [`MAX_FRAME_BYTES`] per frame and [`MAX_MESSAGE_WORDS`] unpacked.
//!
//! `capnp_rpc::twoparty` assumes a byte stream. [`FrameVatNetwork`] implements
//! `capnp_rpc::VatNetwork` on frames instead, so that framing is exact: a frame that is not
//! exactly one message is a protocol error, and packing happens per message. The caller moves
//! frames between the network and the WebSocket.

use std::cell::RefCell;
use std::pin::Pin;
use std::rc::Rc;

use capnp::capability::Promise;
use capnp::message::{Builder, HeapAllocator, Reader, ReaderOptions};
use capnp::serialize::OwnedSegments;
use capnp_rpc::rpc_twoparty_capnp::Side;
use futures::channel::{mpsc, oneshot};
use futures::future::Shared;
use futures::{FutureExt, Stream, StreamExt};

/// The largest frame either side sends or accepts (spec 5.5).
pub const MAX_FRAME_BYTES: usize = 1 << 20;

/// The largest unpacked message accepted, in 8-byte words. Packing only shrinks runs of zero
/// bytes, so this bounds what a frame may expand to before anything is allocated.
pub const MAX_MESSAGE_WORDS: usize = (8 << 20) / 8;

/// How deeply structures in a message may nest.
const MAX_NESTING: i32 = 64;

/// The limits every incoming message is read with.
#[must_use]
pub fn reader_options() -> ReaderOptions {
    let mut options = ReaderOptions::new();
    options.traversal_limit_in_words(Some(MAX_MESSAGE_WORDS));
    options.nesting_limit(MAX_NESTING);
    options
}

/// Packs one message into one frame.
///
/// # Errors
/// If the packed message is larger than [`MAX_FRAME_BYTES`].
pub fn encode(message: &Builder<HeapAllocator>) -> capnp::Result<Vec<u8>> {
    let mut frame = Vec::new();
    capnp::serialize_packed::write_message(&mut frame, message)?;
    if frame.len() > MAX_FRAME_BYTES {
        return Err(capnp::Error::failed(format!(
            "outgoing message is {} bytes packed; the limit is {MAX_FRAME_BYTES}",
            frame.len()
        )));
    }
    Ok(frame)
}

/// Unpacks one frame into exactly one message. This parses network input, and is fuzzed.
///
/// # Errors
/// If the frame is too large, is not a valid packed message, or has bytes after its message.
pub fn decode(frame: &[u8]) -> capnp::Result<Reader<OwnedSegments>> {
    if frame.len() > MAX_FRAME_BYTES {
        return Err(capnp::Error::failed(format!(
            "frame is {} bytes; the limit is {MAX_FRAME_BYTES}",
            frame.len()
        )));
    }
    let mut rest = frame;
    let message = capnp::serialize_packed::read_message(&mut rest, reader_options())?;
    if !rest.is_empty() {
        return Err(capnp::Error::failed(format!(
            "frame has {} bytes after the end of its message",
            rest.len()
        )));
    }
    Ok(message)
}

struct Incoming(Reader<OwnedSegments>);

impl capnp_rpc::IncomingMessage for Incoming {
    fn get_body(&self) -> capnp::Result<capnp::any_pointer::Reader<'_>> {
        self.0.get_root()
    }
}

struct Outgoing {
    message: Builder<HeapAllocator>,
    frames: mpsc::UnboundedSender<Vec<u8>>,
}

impl capnp_rpc::OutgoingMessage for Outgoing {
    fn get_body(&mut self) -> capnp::Result<capnp::any_pointer::Builder<'_>> {
        self.message.get_root()
    }

    fn get_body_as_reader(&self) -> capnp::Result<capnp::any_pointer::Reader<'_>> {
        self.message.get_root_as_reader()
    }

    fn send(self: Box<Self>) -> (Promise<(), capnp::Error>, Rc<Builder<HeapAllocator>>) {
        // The RPC layer may drop the returned promise without polling it, so the frame is
        // queued now (decision 0003). Like capnp-rpc's own write queue, the queue is unbounded:
        // streaming calls have flow control, and the server limits calls in flight.
        let Self { message, frames } = *self;
        let queued = encode(&message).and_then(|frame| {
            frames
                .unbounded_send(frame)
                .map_err(|_| capnp::Error::disconnected("connection closed".into()))
        });
        (
            Promise::from_future(async move { queued }),
            Rc::new(message),
        )
    }

    fn take(self: Box<Self>) -> Builder<HeapAllocator> {
        self.message
    }

    fn size_in_words(&self) -> usize {
        self.message.size_in_words()
    }
}

type FrameStream = Pin<Box<dyn Stream<Item = Vec<u8>>>>;

struct Connection {
    peer: Side,
    incoming: Rc<RefCell<Option<FrameStream>>>,
    outgoing: mpsc::UnboundedSender<Vec<u8>>,
    closed: Option<oneshot::Sender<()>>,
}

impl capnp_rpc::Connection<Side> for Connection {
    fn get_peer_vat_id(&self) -> Side {
        self.peer
    }

    fn new_outgoing_message(
        &mut self,
        first_segment_words: u32,
    ) -> Box<dyn capnp_rpc::OutgoingMessage> {
        Box::new(Outgoing {
            message: Builder::new(HeapAllocator::new().first_segment_words(first_segment_words)),
            frames: self.outgoing.clone(),
        })
    }

    fn receive_incoming_message(
        &mut self,
    ) -> Promise<Option<Box<dyn capnp_rpc::IncomingMessage>>, capnp::Error> {
        let slot = Rc::clone(&self.incoming);
        let Some(mut stream) = slot.borrow_mut().take() else {
            return Promise::err(capnp::Error::failed("concurrent receive".into()));
        };
        Promise::from_future(async move {
            let next = stream.next().await;
            *slot.borrow_mut() = Some(stream);
            match next {
                None => Ok(None),
                Some(frame) => {
                    let message = decode(&frame)?;
                    Ok(Some(
                        Box::new(Incoming(message)) as Box<dyn capnp_rpc::IncomingMessage>
                    ))
                }
            }
        })
    }

    fn shutdown(&mut self, _result: capnp::Result<()>) -> Promise<(), capnp::Error> {
        self.outgoing.close_channel();
        if let Some(closed) = self.closed.take() {
            // The network may already be gone, in which case nobody is waiting.
            let _ = closed.send(());
        }
        Promise::ok(())
    }
}

/// A `VatNetwork` of exactly two parties, carried on a stream of incoming frames and a queue of
/// outgoing ones.
pub struct FrameVatNetwork {
    connection: Option<Connection>,
    side: Side,
    closed: Shared<oneshot::Receiver<()>>,
}

/// Outgoing frames, for the caller to write to the WebSocket. It ends when the connection does.
pub type OutgoingFrames = mpsc::UnboundedReceiver<Vec<u8>>;

impl FrameVatNetwork {
    /// A network for this end, `side`, reading `incoming` frames. Returns it with the queue of
    /// outgoing frames. Ending `incoming` ends the connection.
    pub fn new(
        incoming: impl Stream<Item = Vec<u8>> + 'static,
        side: Side,
    ) -> (Self, OutgoingFrames) {
        let (outgoing, frames) = mpsc::unbounded();
        let (closed_tx, closed_rx) = oneshot::channel();
        let peer = match side {
            Side::Client => Side::Server,
            Side::Server => Side::Client,
        };
        let network = Self {
            connection: Some(Connection {
                peer,
                incoming: Rc::new(RefCell::new(Some(Box::pin(incoming)))),
                outgoing,
                closed: Some(closed_tx),
            }),
            side,
            closed: closed_rx.shared(),
        };
        (network, frames)
    }
}

impl capnp_rpc::VatNetwork<Side> for FrameVatNetwork {
    fn connect(&mut self, host: Side) -> Option<Box<dyn capnp_rpc::Connection<Side>>> {
        if host == self.side {
            return None;
        }
        // The client connects once, taking the only connection.
        self.connection
            .take()
            .map(|c| Box::new(c) as Box<dyn capnp_rpc::Connection<Side>>)
    }

    fn accept(&mut self) -> Promise<Box<dyn capnp_rpc::Connection<Side>>, capnp::Error> {
        if self.side == Side::Server
            && let Some(connection) = self.connection.take()
        {
            return Promise::ok(Box::new(connection));
        }
        Promise::from_future(futures::future::pending())
    }

    fn drive_until_shutdown(&mut self) -> Promise<(), capnp::Error> {
        let closed = self.closed.clone();
        Promise::from_future(async move {
            // A dropped sender also means the connection is gone.
            let _ = closed.await;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn a_frame_is_exactly_one_message() {
        let mut message = Builder::new_default();
        message
            .init_root::<crate::scribant_capnp::scope::Builder<'_>>()
            .set_object(&[7; 16]);
        let frame = encode(&message).unwrap();
        assert!(decode(&frame).is_ok());
        let mut two = frame.clone();
        two.extend_from_slice(&frame);
        assert!(decode(&two).is_err(), "two messages in one frame");
        assert!(decode(&frame[..frame.len() - 1]).is_err(), "a cut frame");
        assert!(decode(&[]).is_err());
        assert!(decode(&vec![0; MAX_FRAME_BYTES + 1]).is_err());
    }

    #[test]
    fn a_frame_cannot_unpack_past_the_limit() {
        // A packed run of zero words expands 2 bytes into up to 256 words; enough of them would
        // claim far more than the limit.
        let mut bomb = Vec::new();
        // A segment table claiming one segment of 0x0FFF_FFFF words.
        bomb.extend_from_slice(&[0xf0, 0xff, 0xff, 0xff, 0x0f]);
        bomb.extend(std::iter::repeat_n([0x00, 0xff], 4096).flatten());
        assert!(decode(&bomb).is_err());
    }
}
