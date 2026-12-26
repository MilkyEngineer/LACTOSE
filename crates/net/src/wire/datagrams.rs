//! The datagrams that need no schema: input, a fragment, a receipt and an end, and the
//! header a state datagram begins with too.

use lactose_core::Result;
use lactose_input::{PlayerInput, REDUNDANT_SAMPLES, SAMPLE_SIZE};
use lactose_net_host::message::{EndReason, MessageSequence};
use lactose_net_host::packet::{AckField, PacketSequence, TickHeader};
use lactose_net_host::transport::MAX_DATAGRAM_BYTES;
use lactose_net_host::wire::{
    DATAGRAM_END, DATAGRAM_FRAGMENT, DATAGRAM_INPUT, DATAGRAM_RECEIPT, DATAGRAM_STATE,
    FRAGMENT_PAYLOAD_BYTES, MAX_CLIENT_FRAGMENTS_PER_MESSAGE, MAX_FRAGMENTS_PER_MESSAGE,
    MAX_MESSAGES_IN_FLIGHT, MAX_REASSEMBLY_BYTES,
};

use super::bytes::{Reader, Sink, append, ascending, invalid};
use super::{Fragment, FromClient, FromServer, InputDatagram, Receipt, ReceiptEntry, WireSchema};

/// A message's sequence, its fragment count and one byte of its bitmap.
const LEAST_RECEIPT_ENTRY: usize = 5;

const LEFT: u8 = 1;
const SEAT_TAKEN: u8 = 2;
const JOIN_ENDED: u8 = 3;
const PROTOCOL: u8 = 4;

/// The kind of a datagram, and what follows it.
fn open(bytes: &[u8]) -> Result<(u8, Reader<'_>)> {
    if bytes.len() > MAX_DATAGRAM_BYTES {
        return Err(invalid("a datagram is longer than its cap"));
    }
    let mut bytes = Reader::new(bytes);
    Ok((bytes.u8()?, bytes))
}

pub(super) fn read_from_server<'a>(schema: &WireSchema, bytes: &'a [u8]) -> Result<FromServer<'a>> {
    let (kind, bytes) = open(bytes)?;
    match kind {
        DATAGRAM_STATE => schema.read_state(bytes).map(FromServer::State),
        DATAGRAM_FRAGMENT => {
            read_fragment(bytes, MAX_FRAGMENTS_PER_MESSAGE).map(FromServer::Fragment)
        }
        // What a server receives, and so what its receipt reports, is a client's.
        DATAGRAM_RECEIPT => {
            read_receipt(bytes, MAX_CLIENT_FRAGMENTS_PER_MESSAGE).map(FromServer::Receipt)
        }
        DATAGRAM_END => read_end(bytes).map(FromServer::End),
        _ => Err(invalid("a datagram no server sends")),
    }
}

pub(super) fn read_from_client(bytes: &[u8]) -> Result<FromClient<'_>> {
    let (kind, bytes) = open(bytes)?;
    match kind {
        DATAGRAM_INPUT => read_input(bytes).map(FromClient::Input),
        DATAGRAM_FRAGMENT => {
            read_fragment(bytes, MAX_CLIENT_FRAGMENTS_PER_MESSAGE).map(FromClient::Fragment)
        }
        DATAGRAM_RECEIPT => read_receipt(bytes, MAX_FRAGMENTS_PER_MESSAGE).map(FromClient::Receipt),
        DATAGRAM_END => read_end(bytes).map(FromClient::End),
        _ => Err(invalid("a datagram no client sends")),
    }
}

pub(super) fn write_header<S: Sink>(header: TickHeader, out: &mut S) {
    out.u16(header.sequence.0);
    out.u32(header.tick.0);
    out.u8(u8::from(header.ack.is_some()));
    if let Some(ack) = header.ack {
        out.u16(ack.latest.0);
        out.u32(ack.bits);
    }
}

pub(super) fn read_header(bytes: &mut Reader<'_>) -> Result<TickHeader> {
    Ok(TickHeader {
        sequence: PacketSequence(bytes.u16()?),
        tick: bytes.tick()?,
        ack: match bytes.u8()? {
            0 => None,
            1 => Some(AckField { latest: PacketSequence(bytes.u16()?), bits: bytes.u32()? }),
            _ => return Err(invalid("a header's flag is neither 0 nor 1")),
        },
    })
}

pub(super) fn write_input(datagram: &InputDatagram, out: &mut Vec<u8>) -> Result<()> {
    check_samples(datagram.samples.len())?;
    append(out, |out| {
        out.u8(DATAGRAM_INPUT);
        write_header(datagram.header, out);
        out.count_u8(datagram.samples.len())?;
        for sample in &datagram.samples {
            sample.validate()?;
            out.bytes(&sample.to_sample_bytes());
        }
        Ok(())
    })
}

fn read_input(mut bytes: Reader<'_>) -> Result<InputDatagram> {
    let header = read_header(&mut bytes)?;
    let count = usize::from(bytes.u8()?);
    check_samples(count)?;
    let samples = bytes.list(count, SAMPLE_SIZE, |bytes| {
        PlayerInput::from_sample_bytes(bytes.take(SAMPLE_SIZE)?)
    })?;
    bytes.finish()?;
    Ok(InputDatagram { header, samples })
}

fn check_samples(count: usize) -> Result<()> {
    if (1..=REDUNDANT_SAMPLES).contains(&count) {
        Ok(())
    } else {
        Err(invalid("an input datagram carries no sample or too many"))
    }
}

pub(super) fn write_fragment(fragment: &Fragment<'_>, out: &mut Vec<u8>) -> Result<()> {
    check_fragment(fragment, MAX_FRAGMENTS_PER_MESSAGE)?;
    out.u8(DATAGRAM_FRAGMENT);
    out.u16(fragment.message.0);
    out.u16(fragment.index);
    out.u16(fragment.count);
    out.bytes(fragment.piece);
    Ok(())
}

fn read_fragment(mut bytes: Reader<'_>, most: usize) -> Result<Fragment<'_>> {
    let fragment = Fragment {
        message: MessageSequence(bytes.u16()?),
        index: bytes.u16()?,
        count: bytes.u16()?,
        piece: bytes.remainder(),
    };
    check_fragment(&fragment, most)?;
    Ok(fragment)
}

/// What the text says of a fragment of a message that may have `most`: the parsers' check,
/// and the channel's receiver's, which is handed a [`Fragment`] whoever made it.
pub(crate) fn check_fragment(fragment: &Fragment<'_>, most: usize) -> Result<()> {
    if !(1..=most).contains(&usize::from(fragment.count)) {
        return Err(invalid("a message has no fragment or too many"));
    }
    if fragment.index >= fragment.count {
        return Err(invalid("a fragment's index is not below its message's count"));
    }
    let len = fragment.piece.len();
    let fits = if fragment.index + 1 == fragment.count {
        (1..=FRAGMENT_PAYLOAD_BYTES).contains(&len)
    } else {
        len == FRAGMENT_PAYLOAD_BYTES
    };
    if fits { Ok(()) } else { Err(invalid("a piece is not as long as its place requires")) }
}

pub(super) fn write_receipt(receipt: &Receipt, out: &mut Vec<u8>) -> Result<()> {
    check_receipt(receipt, MAX_FRAGMENTS_PER_MESSAGE)?;
    append(out, |out| {
        out.u8(DATAGRAM_RECEIPT);
        out.u16(receipt.next.0);
        out.count_u8(receipt.partial.len())?;
        for entry in &receipt.partial {
            out.u16(entry.message.0);
            out.u16(entry.count);
            out.bytes(&entry.held);
        }
        Ok(())
    })
}

/// `most` is how many fragments a message of those the receipt reports may have.
fn read_receipt(mut bytes: Reader<'_>, most: usize) -> Result<Receipt> {
    let next = MessageSequence(bytes.u16()?);
    let count = usize::from(bytes.u8()?);
    let partial = bytes.list(count, LEAST_RECEIPT_ENTRY, |bytes| {
        let (message, count) = (MessageSequence(bytes.u16()?), bytes.u16()?);
        let held = bytes.take(usize::from(count).div_ceil(8))?.to_vec();
        Ok(ReceiptEntry { message, count, held })
    })?;
    bytes.finish()?;
    let receipt = Receipt { next, partial };
    check_receipt(&receipt, most)?;
    Ok(receipt)
}

fn check_receipt(receipt: &Receipt, most: usize) -> Result<()> {
    let ahead = |entry: &ReceiptEntry| entry.message.0.wrapping_sub(receipt.next.0);
    let outside = |entry| usize::from(ahead(entry)) >= MAX_MESSAGES_IN_FLIGHT;
    if receipt.partial.iter().any(outside) {
        return Err(invalid("a receipt's entry is outside its window"));
    }
    ascending(receipt.partial.iter().map(ahead), "a receipt's entries are out of order")?;
    let mut fragments = 0;
    for entry in &receipt.partial {
        let count = usize::from(entry.count);
        if !(1..=most).contains(&count) {
            return Err(invalid("a receipt's message has no fragment or too many"));
        }
        fragments += count;
        if entry.held.len() != count.div_ceil(8) {
            return Err(invalid("a receipt's bitmap is not as long as its count needs"));
        }
        if entry.held.iter().all(|&byte| byte == 0) {
            return Err(invalid("a receipt's entry states no fragment"));
        }
        // The bits of the last byte at and past the count.
        let spare = entry.held.len() * 8 - count;
        if entry.held.last().is_some_and(|last| last.leading_zeros() < spare as u32) {
            return Err(invalid("a receipt's entry states a fragment past the count"));
        }
    }
    // What a receiver holds, counted as it is counted.
    if fragments * FRAGMENT_PAYLOAD_BYTES > MAX_REASSEMBLY_BYTES {
        return Err(invalid("a receipt states more than a receiver holds"));
    }
    Ok(())
}

pub(super) fn write_end(reason: EndReason, out: &mut Vec<u8>) {
    out.u8(DATAGRAM_END);
    out.u8(match reason {
        EndReason::Left => LEFT,
        EndReason::SeatTaken => SEAT_TAKEN,
        EndReason::JoinEnded => JOIN_ENDED,
        EndReason::Protocol => PROTOCOL,
    });
}

fn read_end(mut bytes: Reader<'_>) -> Result<EndReason> {
    let reason = match bytes.u8()? {
        LEFT => EndReason::Left,
        SEAT_TAKEN => EndReason::SeatTaken,
        JOIN_ENDED => EndReason::JoinEnded,
        PROTOCOL => EndReason::Protocol,
        _ => return Err(invalid("an end's reason is not listed")),
    };
    bytes.finish()?;
    Ok(reason)
}
