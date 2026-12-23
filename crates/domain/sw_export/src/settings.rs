//! The settings of an export: the program's, the project's over them, and those of one export over both.

use eventfull_export_core::{DECIMALS_MAX, DecimalMark, FormatInfo, LineEnd, Options, OptionsError, Separator, TimeForm, Units};
use sw_items::export::{ExportDecimal, ExportDigits, ExportLineEnd, ExportSeparator, ExportSettings, ExportTime, ExportUnits};
use sw_session_api::ExportRefused;
use sw_settings as program;

/// The program's settings as a project would keep them: each one is set.
pub fn program(settings: &program::ExportsSettings) -> ExportSettings {
    ExportSettings {
        separator: Some(match settings.separator {
            program::ExportSeparator::Comma => ExportSeparator::Comma,
            program::ExportSeparator::Semicolon => ExportSeparator::Semicolon,
            program::ExportSeparator::Tab => ExportSeparator::Tab,
        }),
        decimal: Some(match settings.decimal {
            program::ExportDecimal::Point => ExportDecimal::Point,
            program::ExportDecimal::Comma => ExportDecimal::Comma,
        }),
        line_end: Some(match settings.line_end {
            program::ExportLineEnd::Lf => ExportLineEnd::Lf,
            program::ExportLineEnd::CrLf => ExportLineEnd::CrLf,
        }),
        units: Some(match settings.units {
            program::ExportUnits::Header => ExportUnits::Header,
            program::ExportUnits::Row => ExportUnits::Row,
            program::ExportUnits::None => ExportUnits::None,
        }),
        time: Some(match settings.time {
            program::ExportTime::Relative => ExportTime::Relative,
            program::ExportTime::Absolute => ExportTime::Absolute,
            program::ExportTime::Ticks => ExportTime::Ticks,
        }),
        digits: Some(match settings.digits {
            program::ExportDigits::All => ExportDigits::All,
            program::ExportDigits::Fixed(decimals) => ExportDigits::Fixed(decimals.get()),
        }),
        provenance: Some(settings.provenance.0),
    }
}

/// `settings` without the values this version does not know, as a project of a newer one may hold: each of those is
/// the program's.
pub fn known(settings: ExportSettings) -> ExportSettings {
    ExportSettings {
        separator: settings.separator.filter(|v| !matches!(v, ExportSeparator::Unknown(_))),
        decimal: settings.decimal.filter(|v| !matches!(v, ExportDecimal::Unknown(_))),
        line_end: settings.line_end.filter(|v| !matches!(v, ExportLineEnd::Unknown(_))),
        units: settings.units.filter(|v| !matches!(v, ExportUnits::Unknown(_))),
        time: settings.time.filter(|v| !matches!(v, ExportTime::Unknown(_))),
        digits: settings.digits.filter(|v| !matches!(v, ExportDigits::Unknown(_))),
        provenance: settings.provenance,
    }
}

/// What the format of `info` writes with `settings`; one not set, or not known, is the base's own default. A setting
/// the format does not use contradicts no other.
///
/// # Errors
///
/// [ExportRefused] for settings no file can be written with.
pub fn options(settings: ExportSettings, info: &FormatInfo) -> Result<Options, ExportRefused> {
    let base = Options::default();
    let options = Options {
        separator: match settings.separator {
            // A tab is no decimal sign.
            _ if !info.uses.separator => Separator::Tab,
            Some(ExportSeparator::Comma) => Separator::Comma,
            Some(ExportSeparator::Semicolon) => Separator::Semicolon,
            Some(ExportSeparator::Tab) => Separator::Tab,
            Some(ExportSeparator::Unknown(_)) | None => base.separator,
        },
        decimal: match settings.decimal {
            Some(ExportDecimal::Point) => DecimalMark::Point,
            Some(ExportDecimal::Comma) => DecimalMark::Comma,
            Some(ExportDecimal::Unknown(_)) | None => base.decimal,
        },
        line_end: match settings.line_end {
            Some(ExportLineEnd::Lf) => LineEnd::Lf,
            Some(ExportLineEnd::CrLf) => LineEnd::CrLf,
            Some(ExportLineEnd::Unknown(_)) | None => base.line_end,
        },
        units: match settings.units {
            Some(ExportUnits::Header) => Units::Header,
            Some(ExportUnits::Row) => Units::Row,
            Some(ExportUnits::None) => Units::None,
            Some(ExportUnits::Unknown(_)) | None => base.units,
        },
        time: match settings.time {
            Some(ExportTime::Relative) => TimeForm::Relative,
            Some(ExportTime::Absolute) => TimeForm::Absolute,
            Some(ExportTime::Ticks) => TimeForm::Ticks,
            Some(ExportTime::Unknown(_)) | None => base.time,
        },
        decimals: match settings.digits {
            Some(ExportDigits::Fixed(decimals)) => Some(decimals),
            Some(ExportDigits::All | ExportDigits::Unknown(_)) | None => None,
        },
        provenance: settings.provenance.unwrap_or(base.provenance),
    };
    options.check().map_err(refused)?;
    Ok(options)
}

/// Why settings that contradict each other are refused.
pub(crate) fn refused(error: OptionsError) -> ExportRefused {
    match error {
        OptionsError::SameMark => ExportRefused::SameMark,
        OptionsError::Decimals(_) => ExportRefused::Decimals { max: DECIMALS_MAX },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format;

    /// The options of format `id` with `settings` of one export over a project's and the program's defaults.
    fn in_force(id: &str, settings: ExportSettings, project: ExportSettings) -> Result<Options, ExportRefused> {
        let under = known(project).over(program(&program::ExportsSettings::default()));
        options(known(settings).over(under), format(id).expect("a format").info())
    }

    #[test]
    fn a_setting_of_the_export_goes_before_the_projects_and_that_before_the_programs() {
        let project = ExportSettings {
            separator: Some(ExportSeparator::Semicolon),
            decimal: Some(ExportDecimal::Comma),
            ..ExportSettings::default()
        };
        let mine = ExportSettings { separator: Some(ExportSeparator::Tab), ..ExportSettings::default() };
        let options = in_force("csv", mine, project).expect("settings that agree");
        assert_eq!((options.separator, options.decimal), (Separator::Tab, DecimalMark::Comma));
        assert_eq!(options.line_end, LineEnd::Lf, "the program's");
    }

    #[test]
    fn a_comma_for_both_signs_is_refused_only_where_the_format_writes_both() {
        let commas = ExportSettings { decimal: Some(ExportDecimal::Comma), ..ExportSettings::default() };
        assert_eq!(in_force("csv", commas, ExportSettings::default()), Err(ExportRefused::SameMark));
        assert!(in_force("tsv", commas, ExportSettings::default()).is_ok());
        assert!(in_force("xlsx", commas, ExportSettings::default()).is_ok());
    }

    #[test]
    fn a_value_of_a_newer_version_is_the_programs() {
        let newer = ExportSettings { units: Some(ExportUnits::Unknown(9)), ..ExportSettings::default() };
        assert_eq!(in_force("csv", ExportSettings::default(), newer).expect("agree").units, Units::Header);
    }

    #[test]
    fn too_many_decimals_are_refused() {
        let many = ExportSettings { digits: Some(ExportDigits::Fixed(18)), ..ExportSettings::default() };
        assert_eq!(in_force("csv", many, ExportSettings::default()), Err(ExportRefused::Decimals { max: 17 }));
    }
}
