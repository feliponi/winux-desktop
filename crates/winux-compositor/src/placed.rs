//! Puts the picture of one screen into its part of a larger one.

use smithay::{
    backend::renderer::{
        element::{
            Element, Id, Kind, RenderElement, UnderlyingStorage,
            utils::{CropRenderElement, Relocate, RelocateRenderElement},
        },
        gles::{GlesError, GlesFrame, GlesRenderer},
        utils::{CommitCounter, DamageSet, OpaqueRegions},
    },
    utils::{Buffer, Physical, Point, Rectangle, Scale, Transform, user_data::UserDataMap},
};

use crate::render::SceneElement;

/// Keeps the scale of its screen, whatever that of the larger picture is.
pub struct Placed {
    element: RelocateRenderElement<CropRenderElement<SceneElement>>,
    scale: Scale<f64>,
}

impl Placed {
    /// Nothing if the element is not on the screen at all.
    pub fn new(element: SceneElement, scale: f64, part: Rectangle<i32, Physical>) -> Option<Self> {
        let screen = Rectangle::from_size(part.size);
        let element = CropRenderElement::from_element(element, scale, screen)?;
        let element = RelocateRenderElement::from_element(element, part.loc, Relocate::Relative);
        Some(Self { element, scale: scale.into() })
    }
}

impl Element for Placed {
    fn id(&self) -> &Id {
        self.element.id()
    }

    fn current_commit(&self) -> CommitCounter {
        self.element.current_commit()
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        self.element.src()
    }

    fn geometry(&self, _: Scale<f64>) -> Rectangle<i32, Physical> {
        self.element.geometry(self.scale)
    }

    fn location(&self, _: Scale<f64>) -> Point<i32, Physical> {
        self.element.location(self.scale)
    }

    fn transform(&self) -> Transform {
        self.element.transform()
    }

    fn damage_since(
        &self,
        _: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        self.element.damage_since(self.scale, commit)
    }

    fn opaque_regions(&self, _: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        self.element.opaque_regions(self.scale)
    }

    fn alpha(&self) -> f32 {
        self.element.alpha()
    }

    fn kind(&self) -> Kind {
        self.element.kind()
    }
}

impl RenderElement<GlesRenderer> for Placed {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        cache: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        self.element.draw(frame, src, dst, damage, opaque_regions, cache)
    }

    fn underlying_storage(&self, renderer: &mut GlesRenderer) -> Option<UnderlyingStorage<'_>> {
        self.element.underlying_storage(renderer)
    }
}
