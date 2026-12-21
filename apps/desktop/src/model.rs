//! The one copy of the service's status that the views draw from.
//!
//! Views hold an `Entity<ServiceModel>`, read [`ServiceModel::status`] as they render and observe the model, so a
//! newer status reaches all of them at once and only a changed one redraws anything. Commands go to the service
//! through [`ServiceModel::api`]. Who asks for a newer status, and how often, is the owner's business (the shell
//! polls).

use std::rc::Rc;
use std::sync::Arc;

use companion_service::{AdminApi, AdminStatus};
use gpui_kit::Context;

pub struct ServiceModel {
    api: Arc<dyn AdminApi>,
    status: Rc<AdminStatus>,
}

impl std::fmt::Debug for ServiceModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceModel")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl ServiceModel {
    pub fn new(api: Arc<dyn AdminApi>) -> Self {
        let status = Rc::new(api.status());
        Self { api, status }
    }

    /// The service, for commands. Every call is quick and safe on the UI thread.
    pub fn api(&self) -> Arc<dyn AdminApi> {
        Arc::clone(&self.api)
    }

    /// The status as last read.
    pub fn status(&self) -> Rc<AdminStatus> {
        Rc::clone(&self.status)
    }

    /// Read the status again. Observers hear of it only if it changed.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let status = self.api.status();
        if *self.status != status {
            self.status = Rc::new(status);
            cx.notify();
        }
    }
}
