use crate::api::{Api, FileInfo, Track};
use anyhow::{Context, Result, bail};
use lofty::config::WriteOptions;
use lofty::file::FileType;
use lofty::picture::{Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, Tag, TagExt};
use std::fs::File;
use std::io::{BufReader, Cursor, Seek};
use std::path::PathBuf;

pub fn save(
    api: &Api,
    track: &Track,
    stream: &FileInfo,
    directory: Option<PathBuf>,
) -> Result<PathBuf> {
    let directory = directory
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Music/ymusic")))
        .context("укажите папку сохранения музыки в настройках")?;
    let directory = std::path::absolute(directory)?;
    std::fs::create_dir_all(&directory).context("создание папки сохранения")?;
    let mut output = tempfile::NamedTempFile::new_in(&directory)?;
    api.download_audio(&stream.url, output.as_file_mut())
        .context("загрузка аудио")?;

    let cover = track
        .cover
        .as_deref()
        .and_then(|url| api.fetch_image(url).ok())
        .and_then(cover_picture);
    let extension = write_tags(output.as_file_mut(), cover, track)?;

    let stem = file_stem(track);
    for suffix in 1.. {
        let name = if suffix == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({suffix}).{extension}")
        };
        let path = directory.join(name);
        match output.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                output = error.file;
            }
            Err(error) => return Err(error).context("создание итогового файла"),
        }
    }
    unreachable!()
}

fn file_stem(track: &Track) -> String {
    let name = if track.artists.trim().is_empty() {
        track.title.clone()
    } else {
        format!("{} — {}", track.artists, track.title)
    };
    let mut safe = String::new();
    for ch in name.chars() {
        if safe.len() + ch.len_utf8() > 200 {
            break;
        }
        safe.push(if ch.is_control() || "/\\:*?\"<>|".contains(ch) {
            '_'
        } else {
            ch
        });
    }
    let safe = safe.trim_matches([' ', '.']);
    if safe.is_empty() {
        "Трек".into()
    } else {
        safe.into()
    }
}

fn cover_picture(image: image::DynamicImage) -> Option<Picture> {
    let mut jpeg = Cursor::new(Vec::new());
    image.write_to(&mut jpeg, image::ImageFormat::Jpeg).ok()?;
    let mut picture = Picture::from_reader(&mut jpeg.get_ref().as_slice()).ok()?;
    picture.set_pic_type(PictureType::CoverFront);
    Some(picture)
}

fn write_tags(file: &mut File, cover: Option<Picture>, track: &Track) -> Result<&'static str> {
    file.rewind()?;
    let file_type = Probe::new(BufReader::new(&mut *file))
        .guess_file_type()?
        .file_type()
        .context("не удалось определить формат аудио")?;
    let extension = match file_type {
        FileType::Mpeg => "mp3",
        FileType::Flac => "flac",
        FileType::Mp4 => "m4a",
        FileType::Aac => "aac",
        _ => bail!("неподдерживаемый формат аудио"),
    };

    let mut tag = Tag::new(file_type.primary_tag_type());
    tag.set_title(track.title.clone());
    tag.set_artist(track.artists.clone());
    tag.set_album(track.album.clone());
    if let Some(cover) = cover {
        tag.push_picture(cover);
    }
    file.rewind()?;
    tag.save_to(file, WriteOptions::default())
        .context("запись тегов")?;
    Ok(extension)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::file::TaggedFileExt;
    use std::io::Write;

    #[test]
    fn keeps_original_container_with_tags_and_cover() {
        let cover = cover_picture(image::DynamicImage::new_rgb8(16, 16)).unwrap();
        let track = Track::from_json(&serde_json::json!({
            "id": "1", "title": "Песня / часть 1",
            "artists": [{"name": "Исполнитель"}],
            "albums": [{"title": "Альбом"}],
        }))
        .unwrap();
        assert_eq!(file_stem(&track), "Исполнитель — Песня _ часть 1");
        for (fixture, input, extension, file_type) in [
            (
                "mp3.mp3",
                &include_bytes!("../crates/ymusic-player/tests/data/mp3.mp3")[..],
                "mp3",
                FileType::Mpeg,
            ),
            (
                "pcm16.flac",
                &include_bytes!("../crates/ymusic-player/tests/data/pcm16.flac")[..],
                "flac",
                FileType::Flac,
            ),
            (
                "pcm24.m4a",
                &include_bytes!("../crates/ymusic-player/tests/data/pcm24.m4a")[..],
                "m4a",
                FileType::Mp4,
            ),
            (
                "aac-lc.m4a",
                &include_bytes!("../crates/ymusic-player/tests/data/aac-lc.m4a")[..],
                "m4a",
                FileType::Mp4,
            ),
            (
                "he-aac.m4a",
                &include_bytes!("../crates/ymusic-player/tests/data/he-aac.m4a")[..],
                "m4a",
                FileType::Mp4,
            ),
            (
                "aac-adts.aac",
                &include_bytes!("../crates/ymusic-player/tests/data/aac-adts.aac")[..],
                "aac",
                FileType::Aac,
            ),
        ] {
            let mut output = tempfile::tempfile().unwrap();
            output.write_all(input).unwrap();
            assert_eq!(
                write_tags(&mut output, Some(cover.clone()), &track)
                    .unwrap_or_else(|error| panic!("{fixture}: {error:#}")),
                extension
            );
            output.rewind().unwrap();
            let tagged = lofty::read_from(&mut output).unwrap();
            assert_eq!(tagged.file_type(), file_type);
            let tag = tagged.primary_tag().unwrap();
            assert_eq!(tag.title().as_deref(), Some(track.title.as_str()));
            assert_eq!(tag.artist().as_deref(), Some(track.artists.as_str()));
            assert_eq!(tag.album().as_deref(), Some(track.album.as_str()));
            assert_eq!(tag.pictures()[0].data(), cover.data());
        }
    }
}
