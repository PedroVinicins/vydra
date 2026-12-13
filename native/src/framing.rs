//! Implementação do enquadramento binário do Chrome Native Messaging.
//!
//! Cada mensagem é precedida por 4 bytes em ordem nativa (little-endian nas
//! plataformas suportadas) com o tamanho do JSON em bytes.

use serde::Serialize;
use std::io::{self, Read, Write};

pub const MAX_MESSAGE_SIZE: usize = 1024 * 1024;

pub fn read_message<R: Read>(reader: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut header = [0u8; 4];
    match reader.read_exact(&mut header) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }

    let size = u32::from_ne_bytes(header) as usize;
    if size == 0 || size > MAX_MESSAGE_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Tamanho de mensagem inválido: {size} bytes"),
        ));
    }

    let mut body = vec![0u8; size];
    reader.read_exact(&mut body)?;
    Ok(Some(body))
}

pub fn write_message<W: Write, T: Serialize>(writer: &mut W, value: &T) -> io::Result<()> {
    let payload = serde_json::to_vec(value)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if payload.len() > MAX_MESSAGE_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Mensagem de saída excede o limite permitido",
        ));
    }
    let size = (payload.len() as u32).to_ne_bytes();
    writer.write_all(&size)?;
    writer.write_all(&payload)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn roundtrip_message() {
        let mut buffer = Vec::new();
        let value = serde_json::json!({ "hello": "mundo", "n": 1 });
        write_message(&mut buffer, &value).unwrap();

        let mut cursor = Cursor::new(buffer);
        let body = read_message(&mut cursor).unwrap().expect("mensagem");
        let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(parsed["hello"], "mundo");
    }

    #[test]
    fn eof_returns_none() {
        let mut cursor = Cursor::new(Vec::new());
        assert!(read_message(&mut cursor).unwrap().is_none());
    }

    #[test]
    fn rejects_zero_length_message() {
        let mut cursor = Cursor::new(0u32.to_ne_bytes().to_vec());
        let error = read_message(&mut cursor).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn rejects_oversized_message() {
        let size = (MAX_MESSAGE_SIZE as u32 + 1).to_ne_bytes();
        let mut cursor = Cursor::new(size.to_vec());
        let error = read_message(&mut cursor).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }
}
