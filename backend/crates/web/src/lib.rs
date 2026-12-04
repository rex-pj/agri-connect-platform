//! HTTP adapter: routing, handlers, middleware, request types and error
//! rendering. Handlers only marshal HTTP; business rules live in use cases.

pub mod app_state;
pub(crate) mod constants;
pub(crate) mod cookies;
pub mod error_response;
pub(crate) mod extract;
pub mod features;
pub(crate) mod handlers;
pub(crate) mod labels;
pub mod locale;
pub(crate) mod middleware;
pub(crate) mod pages;
pub(crate) mod requests;
pub mod routes;
pub mod routings;
pub(crate) mod session;
pub(crate) mod shell;
pub mod slug;
pub mod startup;
pub mod views;
