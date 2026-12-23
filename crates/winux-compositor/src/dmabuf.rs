//! Lets GPU applications share buffers with us instead of copying them.

use std::os::unix::fs::MetadataExt;

use smithay::{
    backend::{allocator::dmabuf::Dmabuf, egl::EGLDevice, renderer::ImportDma},
    wayland::dmabuf::{
        DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier,
    },
};

use crate::state::Winux;

impl Winux {
    pub fn advertise_dmabuf(&mut self) {
        let formats = self.backend.renderer().dmabuf_formats();
        // Smithay's own render node lookup needs its DRM backend, so read the number here.
        let feedback =
            EGLDevice::device_for_display(self.backend.renderer().egl_context().display())
                .and_then(|device| device.render_device_path())
                .ok()
                .and_then(|path| std::fs::metadata(path).ok())
                .and_then(|node| {
                    DmabufFeedbackBuilder::new(node.rdev(), formats.clone()).build().ok()
                });
        let dh = &self.display_handle;
        match feedback {
            Some(feedback) => {
                self.dmabuf_state.create_global_with_default_feedback::<Self>(dh, &feedback);
            }
            None => {
                tracing::warn!("no render node found; using the older dmabuf protocol version");
                self.dmabuf_state.create_global::<Self>(dh, formats);
            }
        }
    }
}

impl DmabufHandler for Winux {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }

    fn dmabuf_imported(&mut self, _: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        if self.backend.renderer().import_dmabuf(&dmabuf, None).is_ok() {
            let _ = notifier.successful::<Self>();
        } else {
            notifier.failed();
        }
    }
}
