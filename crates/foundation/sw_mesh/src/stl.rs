//! STL, binary and text: triangles without a unit, an up axis or a colour.

use crate::builder::Builder;
use crate::format::{STL_HEAD_LEN, STL_TRIANGLE_LEN, is_stl_text, stl_len};
use crate::raw::{Words, f32_at};
use crate::{Format, Limits, Mesh, MeshError, Note};

pub(crate) fn read(bytes: &[u8], limits: &Limits) -> Result<Mesh, MeshError> {
    let mut builder = Builder::new(*limits, None, None);
    if is_stl_text(bytes) {
        text(bytes, &mut builder)?;
    } else {
        binary(bytes, &mut builder)?;
    }
    builder.finish(Format::Stl)
}

fn binary(bytes: &[u8], builder: &mut Builder) -> Result<(), MeshError> {
    let stated = stl_len(bytes).ok_or(MeshError::Cut("its head"))?;
    let triangles = (stated - STL_HEAD_LEN as u64) / STL_TRIANGLE_LEN as u64;
    builder.room_for(triangles)?;
    if (bytes.len() as u64) < stated {
        return Err(MeshError::Cut("its triangles"));
    }
    let (head, body) = bytes.split_at(STL_HEAD_LEN);
    let coloured = head.windows(6).any(|there| there == b"COLOR=");
    let corner = |triangle: &[u8], at: usize| {
        let part = |k: usize| f32_at(triangle, at + 4 * k).map_or(f64::NAN, f64::from);
        [part(0), part(1), part(2)]
    };
    for triangle in body.as_chunks::<STL_TRIANGLE_LEN>().0.iter().take(triangles as usize) {
        builder.flat([corner(triangle, 12), corner(triangle, 24), corner(triangle, 36)])?;
    }
    if coloured {
        builder.note(Note::FineColours);
    }
    if bytes.len() as u64 > stated {
        builder.note(Note::MoreBytes);
    }
    Ok(())
}

/// Reads one solid after another. The stated normals are not used: many programs write zeros, and the order of the corners
/// says the same.
fn text(bytes: &[u8], builder: &mut Builder) -> Result<(), MeshError> {
    let mut words = Words::new(bytes);
    while let Some(word) = words.next() {
        if !word.eq_ignore_ascii_case(b"solid") {
            return Err(MeshError::Expected { spot: words.spot(), what: "solid" });
        }
        builder.part(&String::from_utf8_lossy(words.line()), None)?;
        solid(&mut words, builder)?;
    }
    Ok(())
}

/// Reads the facets of a solid and its end.
fn solid(words: &mut Words<'_>, builder: &mut Builder) -> Result<(), MeshError> {
    loop {
        let word = words.next().ok_or(MeshError::Cut("a solid"))?;
        if word.eq_ignore_ascii_case(b"endsolid") {
            words.line();
            return Ok(());
        }
        if !word.eq_ignore_ascii_case(b"facet") {
            return Err(MeshError::Expected { spot: words.spot(), what: "facet or endsolid" });
        }
        builder.flat(facet(words)?)?;
    }
}

/// Reads the corners of a facet, from the word after its first.
fn facet(words: &mut Words<'_>) -> Result<[[f64; 3]; 3], MeshError> {
    words.expect("normal")?;
    // no number is an answer here: some programs write nan for a triangle without an area
    for _ in 0..3 {
        words.next();
    }
    words.expect("outer")?;
    words.expect("loop")?;
    let mut corners = [[0.0; 3]; 3];
    for corner in &mut corners {
        words.expect("vertex")?;
        *corner = words.numbers()?;
    }
    words.expect("endloop")?;
    words.expect("endfacet")?;
    Ok(corners)
}
