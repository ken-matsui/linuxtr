//! The panel's "LY" bulk protocol, ported from MacTR's `LYProtocol.swift`.

use crate::render::{HEIGHT, WIDTH};
use nusb::descriptors::TransferType;
use nusb::io::EndpointWrite;
use nusb::transfer::{Buffer, Bulk, Direction, In, Out};
use nusb::{DeviceInfo, Endpoint, MaybeFuture};
use std::io::{Error, Result, Write};
use std::time::Duration;

const VENDOR: u16 = 0x0416;
const PRODUCT: u16 = 0x5408;

const PACKET: usize = 512;
const HEADER: usize = 16;
const PAYLOAD: usize = PACKET - HEADER;
/// The panel expects packets in groups of four.
const GROUP: usize = 4;
const HANDSHAKE_LEN: usize = 2048;

pub struct Panel {
    output: EndpointWrite<Bulk>,
    input: Endpoint<Bulk, In>,
    packets: Vec<u8>,
    pub model: Model,
}

/// What the panel says about itself.
#[derive(Debug, PartialEq)]
pub struct Model {
    pub pm: u8,
    pub sub: u8,
    pub width: usize,
    pub height: usize,
}

pub fn find() -> Result<Option<DeviceInfo>> {
    Ok(nusb::list_devices().wait()?.find(|d| d.vendor_id() == VENDOR && d.product_id() == PRODUCT))
}

impl Panel {
    pub fn open(info: &DeviceInfo) -> Result<Self> {
        let device = info.open().wait()?;
        let interface = device.claim_interface(0).wait()?;
        let bulk = |direction| {
            let descriptor = interface.descriptor()?;
            let mut found = descriptor.endpoints();
            found.find(|e| e.transfer_type() == TransferType::Bulk && e.direction() == direction).map(|e| e.address())
        };
        let missing = || Error::other("the panel has no bulk endpoints");
        let output = interface.endpoint::<Bulk, Out>(bulk(Direction::Out).ok_or_else(missing)?)?;
        let mut input = interface.endpoint::<Bulk, In>(bulk(Direction::In).ok_or_else(missing)?)?;
        let mut output = output.writer(16 * 1024).with_num_transfers(4).with_write_timeout(Duration::from_secs(5));

        match handshake(&mut output, &mut input) {
            Ok(model) if (model.width, model.height) == (WIDTH, HEIGHT) => {
                Ok(Self { output, input, packets: Vec::new(), model })
            }
            Ok(model) => Err(Error::other(format!("unsupported panel: {model:?}"))),
            Err(e) => {
                // An interrupted frame leaves the panel waiting for the rest of it
                device.reset().wait().ok();
                Err(e)
            }
        }
    }

    /// Send one JPEG frame and wait until the panel acknowledges it.
    pub fn send(&mut self, jpeg: &[u8]) -> Result<()> {
        packetize(jpeg, &mut self.packets);
        self.output.write_all(&self.packets)?;
        self.output.flush()?;
        read(&mut self.input).map(|_| ())
    }
}

fn read(input: &mut Endpoint<Bulk, In>) -> Result<Buffer> {
    Ok(input.transfer_blocking(Buffer::new(PACKET), Duration::from_secs(1)).into_result()?)
}

fn handshake(output: &mut EndpointWrite<Bulk>, input: &mut Endpoint<Bulk, In>) -> Result<Model> {
    let mut hello = [0; HANDSHAKE_LEN];
    hello[..2].copy_from_slice(&[0x02, 0xff]);
    hello[8] = 1;
    output.write_all(&hello)?;
    output.flush()?;
    let reply = read(input)?;
    identify(&reply)
        .ok_or_else(|| Error::other(format!("unexpected handshake: {:02x?}", &reply[..reply.len().min(37)])))
}

fn identify(reply: &[u8]) -> Option<Model> {
    if reply.len() < 37 || reply[0] != 3 || reply[1] != 0xff || reply[8] != 1 {
        return None;
    }
    let pm = 64 + if reply[20] <= 3 { 1 } else { reply[20] };
    let (width, height) = match pm {
        65 | 66 => (1920, 480),
        68 => (1280, 480),
        69 => (1920, 440),
        _ => (0, 0),
    };
    Some(Model { pm, sub: reply[22].wrapping_add(1), width, height })
}

/// Split a frame into 512-byte packets with a 16-byte header each.
fn packetize(frame: &[u8], out: &mut Vec<u8>) {
    let count = frame.len() / PAYLOAD + 1;
    out.clear();
    out.resize(count.next_multiple_of(GROUP) * PACKET, 0);
    for (i, packet) in out.as_chunks_mut::<PACKET>().0.iter_mut().take(count).enumerate() {
        let data = &frame[i * PAYLOAD..frame.len().min((i + 1) * PAYLOAD)];
        packet[..2].copy_from_slice(&[0x01, 0xff]);
        packet[2..6].copy_from_slice(&(frame.len() as u32).to_le_bytes());
        packet[6..8].copy_from_slice(&(data.len() as u16).to_le_bytes());
        packet[8] = 1;
        packet[9..11].copy_from_slice(&(count as u16).to_le_bytes());
        packet[11..13].copy_from_slice(&(i as u16).to_le_bytes());
        packet[HEADER..][..data.len()].copy_from_slice(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_carry_the_whole_frame() {
        for len in [1, 495, 496, 497, 2000, 100_000] {
            let frame: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let mut out = Vec::new();
            packetize(&frame, &mut out);
            assert_eq!(out.len() % (GROUP * PACKET), 0);
            let count = u16::from_le_bytes([out[9], out[10]]) as usize;
            let mut data: Vec<u8> = Vec::new();
            for (i, p) in out.chunks(PACKET).take(count).enumerate() {
                assert_eq!(p[..2], [1, 0xff]);
                assert_eq!(u32::from_le_bytes(p[2..6].try_into().unwrap()) as usize, len);
                assert_eq!(u16::from_le_bytes([p[11], p[12]]) as usize, i);
                let n = u16::from_le_bytes([p[6], p[7]]) as usize;
                data.extend(&p[HEADER..HEADER + n]);
            }
            assert_eq!(data, frame);
        }
    }

    #[test]
    fn identifies_the_trofeo_9_16() {
        let mut reply = [0; 512];
        (reply[0], reply[1], reply[8]) = (3, 0xff, 1);
        assert_eq!(identify(&reply), Some(Model { pm: 65, sub: 1, width: 1920, height: 480 }));
        reply[8] = 0;
        assert_eq!(identify(&reply), None);
    }
}
