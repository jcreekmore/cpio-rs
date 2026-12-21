use cpio::{newc, NewcBuilder, NewcReader};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};

fn archive(name: &str) -> io::Result<Vec<u8>> {
    let mut writer = NewcBuilder::new(name).write(Vec::new(), 3);
    writer.write_all(b"foo")?;
    newc::trailer(writer.finish()?)
}

#[test]
fn read_concatenated_archives() -> io::Result<()> {
    for padding in [0, 276, 1025] {
        let mut data = archive("a")?;
        data.resize(data.len() + padding, 0);
        data.extend(archive("b")?);
        data.resize(data.len() + padding, 0);

        let mut input = BufReader::with_capacity(7, data.as_slice());
        for (index, name) in ["a", "b"].iter().enumerate() {
            let reader = NewcReader::new(&mut input)?;
            assert_eq!(reader.entry().name(), *name);
            reader.finish_with_archive_padding()?;
            let trailer = NewcReader::new(&mut input)?;
            assert!(trailer.entry().is_trailer());
            trailer.finish_with_archive_padding()?;
            assert_eq!(input.fill_buf()?.is_empty(), index == 1);
        }
    }
    Ok(())
}

#[test]
fn finish_leaves_archive_padding_unread() -> io::Result<()> {
    let mut data = newc::trailer(Vec::new())?;
    data.extend([0; 8]);
    data.extend(archive("next")?);

    // Box<dyn Read> deliberately exposes no BufRead interface.
    let input: Box<dyn Read> = Box::new(data.as_slice());
    let mut rest = NewcReader::new(input)?.finish()?;
    let mut padding = [1; 8];
    rest.read_exact(&mut padding)?;
    assert_eq!(padding, [0; 8]);
    assert_eq!(NewcReader::new(rest)?.entry().name(), "next");
    Ok(())
}

#[test]
fn buffered_finish_leaves_bytes_after_regular_entry_unread() -> io::Result<()> {
    let mut data = NewcBuilder::new("file").write(Vec::new(), 0).finish()?;
    data.extend([0; 8]);
    let rest = NewcReader::new(data.as_slice())?.finish_with_archive_padding()?;
    assert_eq!(rest, &[0; 8]);
    Ok(())
}

#[test]
fn malformed_next_header_is_preserved() -> io::Result<()> {
    for (header, kind) in [
        (&b"badbad070701"[..], ErrorKind::InvalidData),
        (&b"070701"[..], ErrorKind::UnexpectedEof),
    ] {
        let mut data = newc::trailer(Vec::new())?;
        data.extend([0; 8]);
        data.extend(header);
        let rest = NewcReader::new(data.as_slice())?.finish_with_archive_padding()?;
        assert_eq!(rest, header);
        assert_eq!(NewcReader::new(rest).err().unwrap().kind(), kind);
    }
    Ok(())
}

#[test]
fn buffered_finish_retries_interruptions_and_propagates_other_errors() -> io::Result<()> {
    struct FailingReader(bool);
    impl Read for FailingReader {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            if self.0 {
                self.0 = false;
                return Err(ErrorKind::Interrupted.into());
            }
            Err(ErrorKind::BrokenPipe.into())
        }
    }

    let data = newc::trailer(Vec::new())?;
    let input = BufReader::new(data.as_slice().chain(FailingReader(true)));
    let result = NewcReader::new(input)?.finish_with_archive_padding();
    assert_eq!(result.err().unwrap().kind(), ErrorKind::BrokenPipe);
    Ok(())
}
