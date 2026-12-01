use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::TcpStream;
use tfhe::{CompressedServerKey, FheBool, FheInt8};

#[derive(Serialize, Deserialize)]
pub struct InitPacket {
    pub compressed_server_key: CompressedServerKey,
    pub enc_spoint: Vec<FheInt8>,
    pub enc_dpoint: Vec<FheInt8>,
    pub enc_zero: FheInt8,
    pub enc_one: FheInt8,
}

#[derive(Serialize, Deserialize)]
pub struct CheckReq {
    pub is_enc: FheBool,
    pub enc_h: FheInt8,
}

#[derive(Serialize, Deserialize)]
pub struct CheckResp {
    pub pass_sign: bool,
    pub dec_h: i8,
}

pub fn send_msg<T: Serialize>(stream: &mut TcpStream, msg: &T) {
    let bytes = bincode::serialize(msg).unwrap();
    let len = bytes.len() as u32;
    stream.write_all(&len.to_be_bytes()).unwrap();
    stream.write_all(&bytes).unwrap();
    stream.flush().unwrap();
}

pub fn recv_msg<T: for<'a> Deserialize<'a>>(stream: &mut TcpStream) -> T {
    let mut len_bytes = [0u8; 4];
    stream.read_exact(&mut len_bytes).unwrap();
    let len = u32::from_be_bytes(len_bytes) as usize;
    let mut buffer = vec![0u8; len];
    stream.read_exact(&mut buffer).unwrap();
    bincode::deserialize(&buffer).unwrap()
}