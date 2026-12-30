use std::time::{Duration, Instant};
use vibesync::{Role, Setup, State, Sync};

#[track_caller]
fn wait(check: impl Fn() -> bool) -> impl Future<Output = ()> {
    let place = std::panic::Location::caller();
    let start = Instant::now();
    async move {
        while !check() {
            assert!(start.elapsed() < Duration::from_secs(20), "nothing happened within 20 seconds, {place}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [server, email, password, names @ ..] = args.as_slice() else {
        return Err("probe <server> <email> <password> [space to keep]…".into());
    };
    let home = std::env::temp_dir().join(format!("vibesync-probe-{}", vibesync::fresh_id()?));
    let device = |name: &str| {
        let home = home.join(name);
        Sync::open(Setup { app: "vibenote".into(), device: name.into(), vault: home.join("account.bin"), home })
    };
    let ((one, _one), (two, _two)) = (device("Laptop")?, device("Desktop-PC")?);
    one.sign_in(server, email, password).await?;
    two.sign_in(server, email, password).await?;
    wait(|| one.state() == State::Live && two.state() == State::Live).await;
    let space = one.make_space("Probe", "vibenote/notebook").await?;
    wait(|| two.spaces().iter().any(|own| own.id == space)).await;
    let (here, there) = (one.doc(&space, "page")?, two.doc(&space, "page")?);
    let mut times = Vec::new();
    for step in 0..20 {
        let start = Instant::now();
        here.set_text("text", &format!("Schritt {step}"))?;
        wait(|| there.text("text") == format!("Schritt {step}")).await;
        times.push(start.elapsed().as_millis());
    }
    let picture = vec![7; 5 << 20];
    let stored = one.put_file(&space, picture.clone()).await?;
    assert_eq!(two.get_file(&space, &stored).await?, picture);
    let link = one.share_link(&space, Role::Viewer, 1, 1).await?;
    assert_eq!(two.look_at_link(&link).await?.name, "Probe");
    one.remove_space(&space).await?;
    for name in names {
        let (name, kind) = name.split_once('=').unwrap_or((name, "vibenote/notebook"));
        let space = one.make_space(name, kind).await?;
        one.doc(&space, "page")?.set_text("text", &"Beispiel ".repeat(9000))?;
        one.put_file(&space, (0..3_000_000_u32).map(|at| (at.wrapping_mul(at) >> 5) as u8).collect()).await?;
    }
    wait(|| one.is_sent()).await;
    times.sort_unstable();
    println!("everything works, a change arrives after {} ms, at most {} ms", times[times.len() / 2], times[times.len() - 1]);
    if names.is_empty() {
        one.sign_out().await?;
        two.sign_out().await?;
    }
    drop((here, there, one, two));
    let _ = std::fs::remove_dir_all(home);
    Ok(())
}
