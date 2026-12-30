use crate::desk::Desk;
use crate::host::Host;
use std::collections::BTreeSet;
use std::time::Duration;
use vibesync::Role;

struct Dice(u64);

impl Dice {
    fn roll(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % most.max(1)
    }
}

fn act(desk: &Desk, dice: &mut Dice, word: &str) -> bool {
    let names = desk.names();
    let pick = |dice: &mut Dice| names.get(dice.roll(names.len())).cloned();
    match (dice.roll(10), pick(dice)) {
        (0..=1, _) | (_, None) => {
            let path = format!("Ordner {}/Seite {}.md", dice.roll(3), dice.roll(6));
            if desk.root.join(&path).exists() {
                return false;
            }
            desk.put(&path, format!("{word}\n"));
        }
        (2, Some(name)) => {
            let to = desk.root.join(format!("Ordner {}/Name {}.md", dice.roll(3), dice.roll(9)));
            if to.exists() || std::fs::create_dir_all(to.parent().unwrap()).is_err() {
                return false;
            }
            let _ = std::fs::rename(desk.root.join(name), to);
            desk.mirror.nudge();
            return false;
        }
        (_, Some(name)) => {
            let Ok(text) = std::fs::read_to_string(desk.root.join(&name)) else { return false };
            let mut lines: Vec<String> = text.lines().map(String::from).collect();
            lines.insert(dice.roll(lines.len() + 1), word.to_owned());
            desk.put(&name, lines.join("\n") + "\n");
        }
    }
    true
}

async fn storm(seed: u64) {
    let mut host = Host::start().await;
    let (anna, ben, _) = Desk::two(&host, Role::Editor).await;
    let (mut dice, mut words) = (Dice(seed), BTreeSet::new());
    for round in 0..4 {
        if round % 2 == 1 {
            host.stop().await;
        }
        for step in 0..8 {
            for (who, desk) in [("anna", &anna), ("ben", &ben)] {
                let word = format!("{who}-{round}-{step}");
                if act(desk, &mut dice, &word) {
                    words.insert(word);
                }
            }
            tokio::time::sleep(Duration::from_millis(dice.roll(700) as u64)).await;
        }
        if round % 2 == 1 {
            host.again().await;
        }
    }
    anna.mirror.nudge();
    ben.mirror.nudge();
    let whole = |all: &std::collections::BTreeMap<String, Vec<u8>>| {
        let text: String = all.values().map(|data| String::from_utf8_lossy(data).into_owned()).collect::<Vec<_>>().join("\n");
        let there: BTreeSet<&str> = text.lines().collect();
        words.iter().all(|word| there.contains(word.as_str()))
    };
    tokio::time::timeout(Duration::from_secs(12), async {
        while !whole(&anna.all()) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        let all: String = anna.all().values().map(|data| String::from_utf8_lossy(data).into_owned()).collect();
        let lost: Vec<_> = words.iter().filter(|word| !all.lines().any(|line| line == *word)).collect();
        panic!("seed {seed} lost {lost:?}");
    });
    anna.alike(&ben, whole).await;
    let conflicts = anna.names().iter().filter(|name| name.contains("conflict")).count();
    println!("seed {seed}: {} files, {} words, {conflicts} conflicts", anna.names().len(), words.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_written_is_ever_lost() {
    let seeds = std::env::var("SEEDS").ok().and_then(|seeds| seeds.parse().ok()).unwrap_or(6);
    let storms: Vec<_> = (1..=seeds).map(|seed| tokio::spawn(storm(seed * 77))).collect();
    for storm in storms {
        storm.await.unwrap();
    }
}
