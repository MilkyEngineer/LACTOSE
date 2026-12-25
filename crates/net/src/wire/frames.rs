//! The one zstd frame a message to a client travels as.

use std::sync::Arc;

use lactose_core::{Error, ErrorKind, Result};
use lactose_net_host::wire::{MAX_EXPANDED_MESSAGE_BYTES, MAX_MESSAGE_BYTES};
use zstd::zstd_safe::{self, CParameter};

use super::bytes::invalid;

/// The level `lactose_net_host::wire` names: a frame's bytes are pinned by it.
const LEVEL: i32 = 3;

/// A zstd frame's first four bytes; a skippable frame's are others.
const FRAME_MAGIC: [u8; 4] = zstd_safe::zstd_sys::ZSTD_MAGICNUMBER.to_le_bytes();
/// The bits of the frame's fifth byte, its descriptor, that state a dictionary's ID, a
/// checksum, and the two that a frame of this level never sets (RFC 8878, 3.1.1.1.1).
const DESCRIPTOR_UNUSED: u8 = 0b0001_1111;

/// What a server compresses its messages with: one context, kept from message to message,
/// since a new one costs more than a small message does. One packer owns one. The same
/// bytes on every target for the same message, whatever the context compressed before it.
pub struct Compressor {
    context: zstd::bulk::Compressor<'static>,
    /// The frame before its length is known. Its room is kept for the next message.
    frame: Vec<u8>,
}

impl Compressor {
    /// A context that has compressed nothing. Fails if zstd cannot make one, which is for
    /// want of memory.
    pub fn new() -> Result<Self> {
        let mut context = zstd::bulk::Compressor::new(LEVEL)?;
        context.set_parameter(CParameter::ContentSizeFlag(true))?;
        context.set_parameter(CParameter::ChecksumFlag(false))?;
        context.set_parameter(CParameter::DictIdFlag(false))?;
        Ok(Self { context, frame: Vec::new() })
    }

    /// `message` as a server's channel fragments it, shared so that one buffer goes to many
    /// clients: one zstd frame at level 3 that states its content size and carries no
    /// checksum and no dictionary. Fails with `InvalidData` for a message longer than
    /// `MAX_EXPANDED_MESSAGE_BYTES`, and with `ResourceExhausted` if the frame is longer
    /// than `MAX_MESSAGE_BYTES`.
    pub fn compress(&mut self, message: &[u8]) -> Result<Arc<[u8]>> {
        if message.len() > MAX_EXPANDED_MESSAGE_BYTES {
            return Err(invalid("a message is longer than a client expands"));
        }
        self.frame.clear();
        self.frame.reserve(zstd_safe::compress_bound(message.len()));
        self.context.compress_to_buffer(message, &mut self.frame)?;
        if self.frame.len() > MAX_MESSAGE_BYTES {
            return Err(Error::new(
                ErrorKind::ResourceExhausted,
                "a message is longer than the channel carries, as compressed",
            ));
        }
        Ok(Arc::from(self.frame.as_slice()))
    }
}

/// The message a frame holds, as a client expands it. The size the frame states is a claim
/// and no more: a frame that states none, or more than `MAX_EXPANDED_MESSAGE_BYTES`, is
/// refused before anything is expanded, and one that states less is given room for exactly
/// what it states, so that one that lies ends there. Fails with `InvalidData` for those, for
/// one that expands to another length, and for bytes that are not one whole frame as
/// [`Compressor`] writes it: a checksum, a dictionary, a skippable frame, anything after the
/// frame. A server never calls it.
pub fn expand(frame: &[u8]) -> Result<Vec<u8>> {
    let written_so = frame.starts_with(&FRAME_MAGIC)
        && frame.get(FRAME_MAGIC.len()).is_some_and(|byte| byte & DESCRIPTOR_UNUSED == 0);
    if !written_so || zstd_safe::find_frame_compressed_size(frame) != Ok(frame.len()) {
        return Err(invalid("a message is not one zstd frame as a server writes it"));
    }
    let stated = match zstd_safe::get_frame_content_size(frame) {
        Ok(Some(stated)) if stated <= MAX_EXPANDED_MESSAGE_BYTES as u64 => stated as usize,
        _ => return Err(invalid("a frame states no size, or more than a client expands")),
    };
    let mut message = vec![0; stated];
    if zstd_safe::decompress(message.as_mut_slice(), frame) == Ok(stated) {
        Ok(message)
    } else {
        Err(invalid("a frame does not expand to the size it states"))
    }
}
