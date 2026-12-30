use crate::shared::App;
use crate::{accounts, admin, backups, blobs, changes, links, live, load, me, members, spaces, tickets, web};
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use vibesync_talk::{MOST_BLOB, MOST_CHANGE, MOST_PUSH};

const MOST_ROTATE: usize = 9 * 1024 * 1024;

fn accounts() -> Router<App> {
    Router::new()
        .route("/about", get(accounts::about))
        .route("/register", post(accounts::register))
        .route("/confirm", post(accounts::confirm))
        .route("/start", post(accounts::start))
        .route("/login", post(accounts::login))
        .route("/rescue", post(accounts::rescue))
        .route("/me", get(me::show).post(me::rename))
        .route("/me/code", post(me::code))
        .route("/me/locks", post(me::relock))
        .route("/me/erase", post(me::erase))
        .route("/me/logout", post(me::logout))
        .route("/me/devices", get(me::devices))
        .route("/me/devices/{id}", delete(me::sign_out))
}

fn spaces() -> Router<App> {
    Router::new()
        .route("/find", post(members::find))
        .route("/knock", post(links::knock))
        .route("/spaces", get(spaces::list).post(spaces::make))
        .route("/spaces/{space}", delete(spaces::remove))
        .route("/spaces/{space}/label", post(spaces::relabel))
        .route("/spaces/{space}/accept", post(members::accept))
        .route("/spaces/{space}/leave", post(members::leave))
        .route("/spaces/{space}/members", get(members::list).post(members::add))
        .route("/spaces/{space}/members/{user}", post(members::set_role))
        .route("/spaces/{space}/links", get(links::list).post(links::make))
        .route("/spaces/{space}/links/{link}", delete(links::cut))
}

fn heavy(app: &App) -> Router<App> {
    let limit = DefaultBodyLimit::max;
    Router::new()
        .route("/spaces/{space}/changes", get(changes::pull).post(changes::push).layer(limit(MOST_PUSH)))
        .route("/spaces/{space}/rotate", post(spaces::rotate).layer(limit(MOST_ROTATE)))
        .route("/spaces/{space}/fold", post(changes::fold).layer(limit(17 * MOST_CHANGE)))
        .route("/spaces/{space}/blobs/{blob}", put(blobs::put).get(blobs::get).layer(limit(MOST_BLOB)))
        .route("/spaces/{space}/missing", post(blobs::missing).layer(limit(MOST_PUSH)))
        .route("/spaces/{space}/sweep", post(blobs::sweep).layer(limit(MOST_PUSH)))
        .layer(axum::middleware::from_fn_with_state(app.clone(), load::share))
}

fn control() -> Router<App> {
    Router::new()
        .route("/overview", get(admin::overview))
        .route("/users", get(admin::users))
        .route("/users/{user}", post(admin::edit).delete(admin::remove))
        .route("/tickets", get(tickets::list).post(tickets::make))
        .route("/tickets/{code}", delete(tickets::cut))
        .route("/rules", get(admin::rules).post(admin::set_rules))
        .route("/post", get(admin::post).post(admin::set_post))
        .route("/post/test", post(admin::test_post))
        .route("/backups", get(backups::list).post(backups::make))
        .route("/backups/{name}", get(backups::load))
}

pub fn all(app: App) -> Router {
    let light = accounts().merge(spaces()).nest("/admin", control()).layer(DefaultBodyLimit::max(256 * 1024));
    let api = light.merge(heavy(&app)).route("/live", get(live::open)).fallback(async || StatusCode::NOT_FOUND);
    let api = api.layer(axum::middleware::map_response(web::private));
    Router::new().nest("/api", api).fallback(web::page).with_state(app)
}
