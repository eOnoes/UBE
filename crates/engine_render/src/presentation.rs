use crate::RenderError;
use engine_core::{PresentPreference, PresentationMode, PresentationStatus};
use wgpu::PresentMode;

pub(crate) fn select(
    requested: PresentPreference,
    supported: &[PresentMode],
) -> Result<(PresentMode, PresentationStatus), RenderError> {
    let choices: &[(PresentMode, PresentationMode)] = match requested {
        PresentPreference::Vsync => &[
            (PresentMode::FifoRelaxed, PresentationMode::FifoRelaxed),
            (PresentMode::Fifo, PresentationMode::Fifo),
        ],
        PresentPreference::Uncapped => &[
            (PresentMode::Immediate, PresentationMode::Immediate),
            (PresentMode::Mailbox, PresentationMode::Mailbox),
            (PresentMode::Fifo, PresentationMode::Fifo),
        ],
        PresentPreference::Mailbox => &[
            (PresentMode::Mailbox, PresentationMode::Mailbox),
            (PresentMode::Fifo, PresentationMode::Fifo),
        ],
    };
    let (native, actual) = choices
        .iter()
        .copied()
        .find(|(mode, _)| supported.contains(mode))
        .ok_or(RenderError::UnsupportedSurface)?;
    let fallback = match requested {
        PresentPreference::Vsync => false,
        PresentPreference::Uncapped => actual == PresentationMode::Fifo,
        PresentPreference::Mailbox => actual != PresentationMode::Mailbox,
    };
    Ok((
        native,
        PresentationStatus {
            requested,
            actual,
            fallback,
        },
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_supported_modes_are_selected_and_fallback_is_explicit() {
        for requested in [
            PresentPreference::Vsync,
            PresentPreference::Uncapped,
            PresentPreference::Mailbox,
        ] {
            let (mode, status) = select(requested, &[PresentMode::Fifo]).unwrap();
            assert_eq!(mode, PresentMode::Fifo);
            assert_eq!(status.actual, PresentationMode::Fifo);
            assert_eq!(status.fallback, requested != PresentPreference::Vsync);
            assert!(select(requested, &[]).is_err());
        }
    }
    #[test]
    fn automatic_policy_preserves_vsync_and_prefers_actual_uncapped_modes() {
        let modes = [
            PresentMode::Fifo,
            PresentMode::Mailbox,
            PresentMode::Immediate,
            PresentMode::FifoRelaxed,
        ];
        assert_eq!(
            select(PresentPreference::Vsync, &modes).unwrap().0,
            PresentMode::FifoRelaxed
        );
        assert_eq!(
            select(PresentPreference::Uncapped, &modes).unwrap().0,
            PresentMode::Immediate
        );
        assert_eq!(
            select(PresentPreference::Mailbox, &modes).unwrap().0,
            PresentMode::Mailbox
        );
        let (_, s) = select(
            PresentPreference::Uncapped,
            &[PresentMode::Mailbox, PresentMode::Fifo],
        )
        .unwrap();
        assert!(!s.fallback);
    }
}
