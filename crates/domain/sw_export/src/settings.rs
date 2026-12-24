//! The settings of an export: the program's, the project's over them, and those of one export over both.

use crate::Format;
use eventfull_export_host::ExportError;
use eventfull_export_module::module_api::GroupValueOwned;
use eventfull_export_module::settings::{
    CsvSettings, DECIMALS_MAX, DecimalSign, Group, LineEnd, OriginSettings, Separator, TextSettings, TimeForm, Units, ValueSettings, value,
};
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

/// What `format` writes with `settings`; one not set, or not known, is the format's own default. A setting the format does
/// not use contradicts no other.
///
/// # Errors
///
/// [ExportRefused] for settings no file can be written with.
pub fn options(settings: ExportSettings, format: &Format) -> Result<Options, ExportRefused> {
    let base = Options::default();
    let options = Options {
        csv: CsvSettings {
            separator: separator(settings.separator).unwrap_or(base.csv.separator),
        },
        text: TextSettings {
            decimal_sign: decimal(settings.decimal).unwrap_or(base.text.decimal_sign),
            line_end: line_end(settings.line_end).unwrap_or(base.text.line_end),
        },
        values: ValueSettings {
            units: units(settings.units).unwrap_or(base.values.units),
            time: time(settings.time).unwrap_or(base.values.time),
            decimals: match settings.digits {
                Some(ExportDigits::Fixed(decimals)) => Some(decimals),
                Some(ExportDigits::All | ExportDigits::Unknown(_)) | None => None,
            },
        },
        origin: OriginSettings { facts: settings.provenance.unwrap_or(base.origin.facts) },
    };
    if format.uses::<CsvSettings>() && options.csv.separator == Separator::Comma && options.text.decimal_sign == DecimalSign::Comma {
        return Err(ExportRefused::SameMark);
    }
    if options.values.decimals.is_some_and(|decimals| decimals > DECIMALS_MAX) {
        return Err(ExportRefused::Decimals { max: DECIMALS_MAX });
    }
    Ok(options)
}

/// The settings in force for one export: each group the formats read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    /// What stands between two cells.
    pub csv: CsvSettings,
    /// How a text file writes numbers and lines.
    pub text: TextSettings,
    /// How the values are written.
    pub values: ValueSettings,
    /// Whether the file says where the data is from.
    pub origin: OriginSettings,
}

impl Options {
    /// The groups `format` reads, as its module takes them.
    pub(crate) fn groups(&self, format: &Format) -> Result<Vec<GroupValueOwned>, ExportError> {
        let groups = [
            group(format, &self.csv),
            group(format, &self.text),
            group(format, &self.values),
            group(format, &self.origin),
        ];
        groups.into_iter().flatten().collect()
    }
}

/// `settings` as the module takes them; none where `format` does not read them.
fn group<G: Group>(format: &Format, settings: &G) -> Option<Result<GroupValueOwned, ExportError>> {
    let written = || value(settings).map_err(|e| ExportError::Answer(format!("{} does not write: {e:?}", G::ID)));
    format.uses::<G>().then(written)
}

/// The separator of a format that `set` names; none for one not set or not known.
fn separator(set: Option<ExportSeparator>) -> Option<Separator> {
    match set? {
        ExportSeparator::Comma => Some(Separator::Comma),
        ExportSeparator::Semicolon => Some(Separator::Semicolon),
        ExportSeparator::Tab => Some(Separator::Tab),
        ExportSeparator::Unknown(_) => None,
    }
}

/// The decimal sign of a format that `set` names; none for one not set or not known.
fn decimal(set: Option<ExportDecimal>) -> Option<DecimalSign> {
    match set? {
        ExportDecimal::Point => Some(DecimalSign::Point),
        ExportDecimal::Comma => Some(DecimalSign::Comma),
        ExportDecimal::Unknown(_) => None,
    }
}

/// The line end of a format that `set` names; none for one not set or not known.
fn line_end(set: Option<ExportLineEnd>) -> Option<LineEnd> {
    match set? {
        ExportLineEnd::Lf => Some(LineEnd::Lf),
        ExportLineEnd::CrLf => Some(LineEnd::CrLf),
        ExportLineEnd::Unknown(_) => None,
    }
}

/// Where a format writes units as `set` says; none for one not set or not known.
fn units(set: Option<ExportUnits>) -> Option<Units> {
    match set? {
        ExportUnits::Header => Some(Units::Header),
        ExportUnits::Row => Some(Units::Row),
        ExportUnits::None => Some(Units::None),
        ExportUnits::Unknown(_) => None,
    }
}

/// How a format writes times as `set` says; none for one not set or not known.
fn time(set: Option<ExportTime>) -> Option<TimeForm> {
    match set? {
        ExportTime::Relative => Some(TimeForm::Relative),
        ExportTime::Absolute => Some(TimeForm::Absolute),
        ExportTime::Ticks => Some(TimeForm::Ticks),
        ExportTime::Unknown(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format;

    /// The options of format `id` with `settings` of one export over a project's and the program's defaults.
    fn in_force(id: &str, settings: ExportSettings, project: ExportSettings) -> Result<Options, ExportRefused> {
        let under = known(project).over(program(&program::ExportsSettings::default()));
        options(known(settings).over(under), &format(id).expect("a format"))
    }

    #[test]
    fn a_setting_of_the_export_goes_before_the_projects_and_that_before_the_programs() {
        let project = ExportSettings {
            separator: Some(ExportSeparator::Semicolon),
            decimal: Some(ExportDecimal::Comma),
            ..ExportSettings::default()
        };
        let mine = ExportSettings {
            separator: Some(ExportSeparator::Tab),
            ..ExportSettings::default()
        };
        let options = in_force("csv", mine, project).expect("settings that agree");
        assert_eq!((options.csv.separator, options.text.decimal_sign), (Separator::Tab, DecimalSign::Comma));
        assert_eq!(options.text.line_end, LineEnd::Lf, "the program's");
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
        let newer = ExportSettings {
            units: Some(ExportUnits::Unknown(9)),
            ..ExportSettings::default()
        };
        assert_eq!(in_force("csv", ExportSettings::default(), newer).expect("agree").values.units, Units::Header);
    }

    #[test]
    fn too_many_decimals_are_refused() {
        let many = ExportSettings {
            digits: Some(ExportDigits::Fixed(18)),
            ..ExportSettings::default()
        };
        assert_eq!(in_force("csv", many, ExportSettings::default()), Err(ExportRefused::Decimals { max: 17 }));
    }
}
