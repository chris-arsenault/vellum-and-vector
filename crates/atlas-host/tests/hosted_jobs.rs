#![cfg(feature = "integration-tests")]
//! Stage scheduling, interruption and refinement use python/tools/stages.py.
//! Keep the native atomic head guard under test until publication moves.
use atlas_gis::postgres_maps::{JobCommitGuard, PostgresMaps};
use atlas_map::{Id, MapRef};
use testcontainers::{
    core::{IntoContainerPort, WaitFor},
    runners::SyncRunner,
    GenericImage, ImageExt,
};

fn start_postgis() -> (testcontainers::Container<GenericImage>, String) {
    let container = GenericImage::new("postgis/postgis", "16-3.5")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_PASSWORD", "postgres")
        .start()
        .unwrap();
    let port = container.get_host_port_ipv4(5432).unwrap();
    let url = format!("host=127.0.0.1 port={port} user=postgres password=postgres dbname=postgres");

    let mut client = None;
    for _ in 0..20 {
        if let Ok(c) = postgres::Client::connect(&url, postgres::NoTls) {
            client = Some(c);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let mut client = client.expect("connect to postgis testcontainer");
    client
        .batch_execute("CREATE EXTENSION IF NOT EXISTS postgis;")
        .unwrap();
    client
        .batch_execute(include_str!("../../../db/migrations/001_map_schema.sql"))
        .unwrap();
    client
        .batch_execute(include_str!(
            "../../../db/migrations/002_hosted_workspace.sql"
        ))
        .unwrap();
    client
        .batch_execute(include_str!(
            "../../../db/migrations/003_published_columns.sql"
        ))
        .unwrap();
    (container, url)
}

#[test]
fn stale_and_cancelled_attempts_cannot_advance_the_published_head() {
    let (_container, url) = start_postgis();
    let mut client = postgres::Client::connect(&url, postgres::NoTls).unwrap();
    client
        .batch_execute(include_str!("../../../python/tests/published.sql"))
        .unwrap();
    let job_id = uuid::Uuid::new_v4();
    client.execute("INSERT INTO map.jobs (job_id,subject,kind,status,attempt,request) VALUES ($1,'reader','world','running',2,'{}')", &[&job_id]).unwrap();
    let mut db = PostgresMaps::connect(&url).unwrap();
    let map_id = Id::from_bytes(1u128.to_be_bytes());
    let original = db.find_head(map_id).unwrap().unwrap();
    for attempt in [1, 2] {
        if attempt == 2 {
            client
                .execute(
                    "UPDATE map.jobs SET status='canceled' WHERE job_id=$1",
                    &[&job_id],
                )
                .unwrap();
        }
        let refused = db
            .finish_for_job(
                &MapRef {
                    map_id,
                    revision: Id::from_bytes(*uuid::Uuid::new_v4().as_bytes()),
                },
                &JobCommitGuard {
                    job_id: Id::from_bytes(*job_id.as_bytes()),
                    subject: "reader".into(),
                    attempt,
                    stage_through: 1,
                    target_through: 2,
                    done: false,
                },
            )
            .unwrap();
        assert!(!refused);
        assert_eq!(db.find_head(map_id).unwrap().unwrap(), original);
    }
}
