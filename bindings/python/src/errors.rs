//! Python exception hierarchy for marlin errors.
//!
//! The exceptions are created at the `_core` top-level module by
//! `create_exception!`, then re-bound in each submodule's `__init__.py`
//! (the pure-Python layer) so that `from marlin.ais import AisError`
//! works as expected.

use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;

use marlin_ais::AisError as RustAisError;
use marlin_klv::KlvDecodeError as RustKlvDecodeError;
use marlin_klv::KlvEncodeError as RustKlvEncodeError;
use marlin_nmea_0183::Nmea0183DecodeError as RustNmea0183DecodeError;
use marlin_nmea_envelope::EnvelopeError as RustEnvelopeError;

create_exception!(_core, MarlinError, PyException);
create_exception!(_core, EnvelopeError, MarlinError);
create_exception!(
    _core,
    DecodeError,
    MarlinError,
    "A typed NMEA 0183 decode failed: the sentence has fewer fields than its decoder's floor. The one reason a typed decode fails; a field's value never does, it decodes to a FieldState."
);
create_exception!(
    _core,
    AisError,
    MarlinError,
    "An AIS decode failed for a structural reason: the envelope, the AIVDM wrapper, the armor, a payload length outside its type's layout, or reassembly. `variant` names the reason. A payload-length failure also carries `msg_type`, `total_bits` and `floor_bits` (\"payload_below_floor\") or `ceiling_bits` (\"payload_above_ceiling\"); an attribute that does not apply is None."
);
create_exception!(
    _core,
    ReassemblyError,
    AisError,
    "Multi-sentence reassembly failed: a fragment out of order (`variant` \"reassembly_out_of_order\") or a partial message that timed out (`variant` \"reassembly_timeout\")."
);
create_exception!(
    _core,
    KlvError,
    MarlinError,
    "A KLV decode failed for a structural reason: framing, the checksum, or the mandatory Tag 2 timestamp absent or malformed. A field's value never fails the set, it decodes to a FieldState. `variant` names the reason."
);
create_exception!(
    _core,
    KlvEncodeError,
    KlvError,
    "A KLV encode failed: `tag` is in a field state the wire cannot carry (`variant` \"unencodable\", `kind` the state's kind), or holds a value outside the tag's range or NaN (`variant` \"out_of_range\", `kind` None)."
);

/// Register all exceptions on the given module. Called from `lib.rs`.
pub(crate) fn register(py: Python<'_>, m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("MarlinError", py.get_type::<MarlinError>())?;
    m.add("EnvelopeError", py.get_type::<EnvelopeError>())?;
    m.add("DecodeError", py.get_type::<DecodeError>())?;
    m.add("AisError", py.get_type::<AisError>())?;
    m.add("ReassemblyError", py.get_type::<ReassemblyError>())?;
    m.add("KlvError", py.get_type::<KlvError>())?;
    m.add("KlvEncodeError", py.get_type::<KlvEncodeError>())?;
    Ok(())
}

/// Convert a marlin-nmea-envelope `EnvelopeError` into the Python
/// `EnvelopeError` with a `variant` attribute set to a stable snake-case tag.
pub(crate) fn envelope_err(py: Python<'_>, err: RustEnvelopeError) -> PyErr {
    let (variant, msg) = envelope_variant(&err);
    let pyerr = EnvelopeError::new_err(msg);
    // `setattr` on a freshly-constructed PyException with a static-str key
    // and value cannot fail in practice (no Python-level __setattr__ hook,
    // no allocation path that can fail meaningfully). Discarding the
    // Result keeps the converter infallible for callers.
    let _ = pyerr.value(py).setattr("variant", variant);
    pyerr
}

fn envelope_variant(err: &RustEnvelopeError) -> (&'static str, String) {
    match err {
        RustEnvelopeError::MissingStartDelimiter => ("missing_start_delimiter", err.to_string()),
        RustEnvelopeError::MissingChecksumDelimiter => {
            ("missing_checksum_delimiter", err.to_string())
        }
        RustEnvelopeError::InvalidChecksumDigits => ("invalid_checksum_digits", err.to_string()),
        RustEnvelopeError::ChecksumMismatch { .. } => ("checksum_mismatch", err.to_string()),
        RustEnvelopeError::InvalidUtf8InSentenceType => {
            ("invalid_utf8_in_sentence_type", err.to_string())
        }
        RustEnvelopeError::TalkerTooShort => ("talker_too_short", err.to_string()),
        RustEnvelopeError::MalformedTagBlock => ("malformed_tag_block", err.to_string()),
        RustEnvelopeError::Truncated => ("truncated", err.to_string()),
        RustEnvelopeError::BufferOverflow => ("buffer_overflow", err.to_string()),
        _ => ("other", err.to_string()),
    }
}

/// Convert a marlin-nmea-0183 `Nmea0183DecodeError` into a `DecodeError` (Py).
pub(crate) fn decode_err(err: RustNmea0183DecodeError) -> PyErr {
    DecodeError::new_err(err.to_string())
}

/// Convert a marlin-ais `AisError` into the appropriate Py exception.
/// Reassembly-related variants map to `ReassemblyError`; everything else
/// to `AisError`. Every one carries the `variant`, `msg_type`,
/// `total_bits`, `floor_bits` and `ceiling_bits` attributes, `None` where
/// they do not apply. Envelope-wrapped failures preserve `__cause__`.
pub(crate) fn ais_err(py: Python<'_>, err: RustAisError) -> PyErr {
    use marlin_ais::AisError::{Envelope, ReassemblyOutOfOrder, ReassemblyTimeout};
    let details = AisErrorDetails::of(&err);
    let msg = err.to_string();
    let pyerr = match err {
        ReassemblyTimeout | ReassemblyOutOfOrder => ReassemblyError::new_err(msg),
        Envelope(inner) => {
            let pyerr = AisError::new_err(msg);
            let cause = envelope_err(py, inner);
            // Same setattr-infallibility rationale as envelope_err above.
            let _ = pyerr.value(py).setattr("__cause__", cause.value(py));
            pyerr
        }
        _ => AisError::new_err(msg),
    };
    // Same setattr-infallibility rationale as envelope_err above.
    let value = pyerr.value(py);
    let _ = value.setattr("variant", details.variant);
    let _ = value.setattr("msg_type", details.msg_type);
    let _ = value.setattr("total_bits", details.total_bits);
    let _ = value.setattr("floor_bits", details.floor_bits);
    let _ = value.setattr("ceiling_bits", details.ceiling_bits);
    pyerr
}

/// The attributes of a Python `AisError`: a stable snake-case tag for the
/// variant, and the payload-length fields of the variants that have them.
#[derive(Default)]
struct AisErrorDetails {
    variant: &'static str,
    msg_type: Option<u8>,
    total_bits: Option<usize>,
    floor_bits: Option<usize>,
    ceiling_bits: Option<usize>,
}

impl AisErrorDetails {
    /// A variant with no payload-length fields. `AisError` is
    /// `#[non_exhaustive]`; a variant these bindings do not know is
    /// `"other"`, as in `klv_err`.
    fn tag(variant: &'static str) -> Self {
        Self {
            variant,
            ..Self::default()
        }
    }

    fn of(err: &RustAisError) -> Self {
        match *err {
            RustAisError::PayloadBelowFloor {
                msg_type,
                floor_bits,
                total_bits,
            } => Self {
                variant: "payload_below_floor",
                msg_type: Some(msg_type),
                total_bits: Some(total_bits),
                floor_bits: Some(floor_bits),
                ceiling_bits: None,
            },
            RustAisError::PayloadAboveCeiling {
                msg_type,
                ceiling_bits,
                total_bits,
            } => Self {
                variant: "payload_above_ceiling",
                msg_type: Some(msg_type),
                total_bits: Some(total_bits),
                floor_bits: None,
                ceiling_bits: Some(ceiling_bits),
            },
            RustAisError::Envelope(_) => Self::tag("envelope"),
            RustAisError::NotAnAisSentence => Self::tag("not_an_ais_sentence"),
            RustAisError::MalformedWrapper => Self::tag("malformed_wrapper"),
            RustAisError::InvalidArmorChar(_) => Self::tag("invalid_armor_char"),
            RustAisError::InvalidFillBits(_) => Self::tag("invalid_fill_bits"),
            RustAisError::PayloadTooShort => Self::tag("payload_too_short"),
            RustAisError::PayloadTooLong => Self::tag("payload_too_long"),
            RustAisError::ReassemblyOutOfOrder => Self::tag("reassembly_out_of_order"),
            RustAisError::ReassemblyTimeout => Self::tag("reassembly_timeout"),
            _ => Self::tag("other"),
        }
    }
}

/// Convert a marlin-klv `KlvDecodeError` into a `KlvError` with a `variant`
/// attribute set to a stable snake-case tag.
pub(crate) fn klv_err(py: Python<'_>, err: RustKlvDecodeError) -> PyErr {
    let variant = match err {
        RustKlvDecodeError::Truncated { .. } => "truncated",
        RustKlvDecodeError::LengthOverflow => "length_overflow",
        RustKlvDecodeError::BadChecksum { .. } => "bad_checksum",
        RustKlvDecodeError::MissingChecksum => "missing_checksum",
        RustKlvDecodeError::BadTimestamp => "bad_timestamp",
        RustKlvDecodeError::BadKey => "bad_key",
        _ => "other",
    };
    let pyerr = KlvError::new_err(err.to_string());
    // Same setattr-infallibility rationale as envelope_err above.
    let _ = pyerr.value(py).setattr("variant", variant);
    pyerr
}

/// Convert a marlin-klv `KlvEncodeError` into the Python `KlvEncodeError` with
/// `variant`, `tag` and `kind` attributes. The enum is `#[non_exhaustive]`;
/// a variant these bindings do not know is a binding bug, never an "other".
pub(crate) fn klv_encode_err(py: Python<'_>, err: RustKlvEncodeError) -> PyErr {
    let (variant, tag, kind) = match err {
        RustKlvEncodeError::Unencodable { tag, kind } => ("unencodable", tag, Some(kind.name())),
        RustKlvEncodeError::OutOfRange { tag } => ("out_of_range", tag, None),
        _ => return crate::field::unsupported_variant("KlvEncodeError", &err),
    };
    let pyerr = KlvEncodeError::new_err(err.to_string());
    // Same setattr-infallibility rationale as envelope_err above.
    let value = pyerr.value(py);
    let _ = value.setattr("variant", variant);
    let _ = value.setattr("tag", tag);
    let _ = value.setattr("kind", kind);
    pyerr
}
