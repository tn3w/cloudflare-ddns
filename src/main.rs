use std::{fs, net::Ipv4Addr, path::PathBuf, thread, time::Duration};

use clap::Parser;
use serde::Deserialize;
use serde_json::json;
use ureq::{Agent, RequestBuilder};

const API_URL: &str = "https://api.cloudflare.com/client/v4";
const IP_SERVICES: [&str; 4] = [
    "https://api4.ipify.org",
    "https://ipv4.icanhazip.com",
    "https://ipinfo.io/ip",
    "https://ipv4.seeip.org",
];

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Parser, Deserialize, Default)]
#[command(
    version,
    about = "Keep Cloudflare A records pointed at your public IPv4"
)]
struct Config {
    #[arg(short, long)]
    #[serde(skip)]
    config: Option<PathBuf>,

    #[arg(
        short = 'e',
        long,
        help = "Account email, only needed with a global API key"
    )]
    auth_email: Option<String>,

    #[arg(short = 'k', long, help = "API token (recommended) or global API key")]
    auth_key: Option<String>,

    #[arg(short, long)]
    zone_id: Option<String>,

    #[arg(short = 'i', long, help = "Seconds between checks [default: 300]")]
    reload_interval: Option<u64>,

    #[arg(short, long, help = "Record name, repeatable")]
    #[serde(default)]
    records: Vec<String>,
}

impl Config {
    fn load() -> Result<Self> {
        let mut config = Config::parse();
        let Some(path) = &config.config else {
            return Ok(config);
        };

        let file: Config = toml::from_str(&fs::read_to_string(path)?)?;
        config.auth_email = config.auth_email.or(file.auth_email);
        config.auth_key = config.auth_key.or(file.auth_key);
        config.zone_id = config.zone_id.or(file.zone_id);
        config.reload_interval = config.reload_interval.or(file.reload_interval);
        if config.records.is_empty() {
            config.records = file.records;
        }
        Ok(config)
    }
}

struct Cloudflare {
    agent: Agent,
    auth_email: Option<String>,
    auth_key: String,
    zone_id: String,
}

#[derive(Deserialize)]
struct Response<T> {
    success: bool,
    #[serde(default)]
    errors: Vec<ApiError>,
    result: Option<T>,
}

#[derive(Deserialize)]
struct ApiError {
    code: i64,
    message: String,
}

#[derive(Deserialize)]
struct DnsRecord {
    id: String,
    content: String,
}

impl Cloudflare {
    fn authorize<Body>(&self, request: RequestBuilder<Body>) -> RequestBuilder<Body> {
        let is_global_key = self.auth_key.len() == 37
            && self
                .auth_key
                .chars()
                .all(|character| character.is_ascii_hexdigit());
        if !is_global_key {
            return request.header("Authorization", format!("Bearer {}", self.auth_key));
        }
        let email = self.auth_email.as_deref().unwrap_or_default();
        request
            .header("X-Auth-Key", &self.auth_key)
            .header("X-Auth-Email", email)
    }

    fn records_url(&self) -> String {
        format!("{API_URL}/zones/{}/dns_records", self.zone_id)
    }

    fn find_record(&self, name: &str) -> Result<Option<DnsRecord>> {
        let request = self
            .agent
            .get(self.records_url())
            .query("type", "A")
            .query("name", name);
        let response: Response<Vec<DnsRecord>> =
            self.authorize(request).call()?.body_mut().read_json()?;
        Ok(unwrap_response(response)?.pop())
    }

    fn update_record(&self, record: &DnsRecord, ip: Ipv4Addr) -> Result<()> {
        let url = format!("{}/{}", self.records_url(), record.id);
        let request = self.authorize(self.agent.patch(url));
        let response: Response<serde_json::Value> = request
            .send_json(json!({ "content": ip }))?
            .body_mut()
            .read_json()?;
        unwrap_response(response)?;
        Ok(())
    }
}

fn unwrap_response<T: Default>(response: Response<T>) -> Result<T> {
    if response.success {
        return Ok(response.result.unwrap_or_default());
    }
    let messages: Vec<String> = response
        .errors
        .iter()
        .map(|error| format!("{} (code {})", error.message, error.code))
        .collect();
    Err(format!("Cloudflare API error: {}", messages.join(", ")).into())
}

fn public_ip(agent: &Agent) -> Result<Ipv4Addr> {
    for service in IP_SERVICES {
        let response = agent.get(service).call();
        let Ok(mut response) = response else { continue };
        if let Ok(ip) = response.body_mut().read_to_string()?.trim().parse() {
            return Ok(ip);
        }
    }
    Err("no IP service returned a valid IPv4 address".into())
}

fn sync_records(cloudflare: &Cloudflare, records: &[String]) -> Result<()> {
    let ip = public_ip(&cloudflare.agent)?;
    for name in records {
        match cloudflare.find_record(name) {
            Ok(Some(record)) if record.content == ip.to_string() => {}
            Ok(Some(record)) => match cloudflare.update_record(&record, ip) {
                Ok(()) => println!("Updated {name}: {} -> {ip}", record.content),
                Err(error) => eprintln!("Failed to update {name}: {error}"),
            },
            Ok(None) => eprintln!("No A record named {name} in zone"),
            Err(error) => eprintln!("Failed to look up {name}: {error}"),
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let config = Config::load()?;
    let missing = |field| format!("{field} is required (flag or config file)");
    if config.records.is_empty() {
        return Err(missing("records").into());
    }

    let agent: Agent = Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let cloudflare = Cloudflare {
        agent,
        auth_email: config.auth_email,
        auth_key: config.auth_key.ok_or_else(|| missing("auth_key"))?,
        zone_id: config.zone_id.ok_or_else(|| missing("zone_id"))?,
    };
    let interval = Duration::from_secs(config.reload_interval.unwrap_or(300));

    println!(
        "Watching {} every {}s",
        config.records.join(", "),
        interval.as_secs()
    );
    loop {
        if let Err(error) = sync_records(&cloudflare, &config.records) {
            eprintln!("{error}");
        }
        thread::sleep(interval);
    }
}
