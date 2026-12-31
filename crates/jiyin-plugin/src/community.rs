//! The plugins the community publishes on GitHub, found by the topic MyGo's
//! README asks for, so the same plugins show here.

use serde::Deserialize;
use std::time::Duration;

/// Where GitHub downloads go, as the listener chose in the settings: empty
/// tries built-in mirrors first and falls back to GitHub, `direct` uses GitHub
/// only, and anything else is a mirror prefix put in front of the address.
static GITHUB_MIRROR: std::sync::OnceLock<std::sync::RwLock<String>> =
    std::sync::OnceLock::new();

/// Sets the GitHub download channel.
pub fn set_github_mirror(mode: String) {
    let lock = GITHUB_MIRROR.get_or_init(|| std::sync::RwLock::new(String::new()));
    if let Ok(mut current) = lock.write() {
        *current = mode.trim().to_string();
    }
}

/// The channel in force.
pub fn github_mirror() -> String {
    GITHUB_MIRROR
        .get()
        .and_then(|lock| lock.read().ok().map(|value| value.clone()))
        .unwrap_or_default()
}

/// Mirrors tried before GitHub itself when the channel is automatic. They
/// proxy GitHub's own addresses, so no credentials are ever sent to them.
/// Ordered by measured download speed on a mainland connection; the old
/// ghfast.top no longer resolves and is left out.
const BUILTIN_MIRRORS: [&str; 3] = [
    "https://gh-proxy.org/",
    "https://gh-proxy.com/",
    "https://ghproxy.net/",
];

/// The addresses to try for a GitHub download at `url`, in order: the
/// listener's mirror or the built-in ones first, then GitHub itself, as the
/// channel chooses. A URL that is not GitHub's is returned unchanged.
pub fn github_download_urls(url: &str) -> Vec<String> {
    if !url.contains("github.com/") && !url.contains("githubusercontent.com/") {
        return vec![url.to_string()];
    }
    let mode = github_mirror();
    let mut urls: Vec<String> = Vec::new();
    let mut push = |candidate: String| {
        if !urls.contains(&candidate) {
            urls.push(candidate);
        }
    };
    match mode.as_str() {
        "direct" => push(url.to_string()),
        "" => {
            for mirror in BUILTIN_MIRRORS {
                push(format!("{mirror}{url}"));
            }
            push(url.to_string());
        }
        prefix => {
            let prefix = prefix.trim_end_matches('/');
            push(format!("{prefix}/{url}"));
            push(url.to_string());
        }
    }
    urls
}

/// The topic on GitHub that the README asks plugins to have.
pub const TOPIC: &str = "mygo-music-plugin";

/// How many plugins a page of the community has.
pub const COMMUNITY_PER_PAGE: usize = 30;

const COMMUNITY_LIMIT: usize = 1000;

/// A plugin someone published: a public repository with the topic.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    /// `owner/repo`, to install it from.
    pub repo: String,
    /// The repository's name, without the app's in front.
    pub name: String,
    pub owner: String,
    /// The owner's picture.
    pub avatar: String,
    pub description: String,
    /// Its page on GitHub.
    pub url: String,
    pub stars: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommunityPage {
    pub listings: Vec<Listing>,
    pub more: bool,
}

/// Lists the plugins on GitHub that `query` finds, by their names and what they
/// say of themselves, or all of them without one: the most starred first, as
/// the website does.
pub fn community(query: &str, page: i64) -> Result<CommunityPage, String> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        total_count: i64,
        #[serde(default)]
        items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        full_name: String,
        name: String,
        #[serde(default)]
        description: Option<String>,
        html_url: String,
        #[serde(default)]
        stargazers_count: i64,
        owner: Owner,
    }
    #[derive(Deserialize)]
    struct Owner {
        login: String,
        #[serde(default)]
        avatar_url: String,
    }

    let page = page.max(1);
    let q = format!("{} topic:{} archived:false", query.trim(), TOPIC)
        .trim()
        .to_string();
    let url = format!(
        "https://api.github.com/search/repositories?q={}&sort=stars&per_page={COMMUNITY_PER_PAGE}&page={page}",
        urlencode(&q)
    );
    let answer: Answer = github_json(&url)?;
    let listings: Vec<Listing> = answer
        .items
        .into_iter()
        .map(|r| Listing {
            repo: r.full_name,
            name: short_name(&r.name),
            owner: r.owner.login,
            avatar: r.owner.avatar_url,
            description: r.description.unwrap_or_default(),
            url: r.html_url,
            stars: r.stargazers_count,
        })
        .collect();
    let seen = page as usize * COMMUNITY_PER_PAGE;
    let more = listings.len() == COMMUNITY_PER_PAGE
        && seen < answer.total_count.min(COMMUNITY_LIMIT as i64) as usize;
    Ok(CommunityPage { listings, more })
}

/// Runs a raw GitHub repository search query (`topic:x`, `owner`, keywords…).
pub fn search_listings(search_query: &str, page: i64) -> Result<CommunityPage, String> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        total_count: i64,
        #[serde(default)]
        items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        full_name: String,
        name: String,
        #[serde(default)]
        description: Option<String>,
        html_url: String,
        #[serde(default)]
        stargazers_count: i64,
        owner: Owner,
    }
    #[derive(Deserialize)]
    struct Owner {
        login: String,
        #[serde(default)]
        avatar_url: String,
    }
    let page = page.max(1);
    let url = format!(
        "https://api.github.com/search/repositories?q={}&sort=stars&per_page={COMMUNITY_PER_PAGE}&page={page}",
        urlencode(search_query.trim())
    );
    let answer: Answer = github_json(&url)?;
    let listings: Vec<Listing> = answer
        .items
        .into_iter()
        .map(|r| Listing {
            repo: r.full_name,
            name: short_name(&r.name),
            owner: r.owner.login,
            avatar: r.owner.avatar_url,
            description: r.description.unwrap_or_default(),
            url: r.html_url,
            stars: r.stargazers_count,
        })
        .collect();
    let seen = page as usize * COMMUNITY_PER_PAGE;
    let more = listings.len() == COMMUNITY_PER_PAGE
        && seen < answer.total_count.min(COMMUNITY_LIMIT as i64) as usize;
    Ok(CommunityPage { listings, more })
}

/// One public GitHub repository as a community listing.
pub fn repo_listing(repo: &str) -> Result<Listing, String> {
    #[derive(Deserialize)]
    struct Repo {
        full_name: String,
        name: String,
        #[serde(default)]
        description: Option<String>,
        html_url: String,
        #[serde(default)]
        stargazers_count: i64,
        owner: Owner,
    }
    #[derive(Deserialize)]
    struct Owner {
        login: String,
        #[serde(default)]
        avatar_url: String,
    }
    let repo = repo.trim().trim_matches('/');
    if repo.is_empty() || repo.split('/').count() != 2 {
        return Err(format!("无效的 GitHub 仓库地址: {repo}"));
    }
    let info: Repo = github_json(&format!("https://api.github.com/repos/{repo}"))?;
    Ok(Listing {
        repo: info.full_name,
        name: short_name(&info.name),
        owner: info.owner.login,
        avatar: info.owner.avatar_url,
        description: info.description.unwrap_or_default(),
        url: info.html_url,
        stars: info.stargazers_count,
    })
}

fn github_repo_from_value(item: &serde_json::Value) -> Option<Listing> {
    let full = item
        .get("repo")
        .or_else(|| item.get("full_name"))
        .or_else(|| item.get("repository"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().trim_matches('/').to_string())
        .or_else(|| {
            item.get("html_url")
                .or_else(|| item.get("url"))
                .and_then(|v| v.as_str())
                .and_then(|u| {
                    u.split("github.com/").nth(1).map(|p| {
                        p.split(['/', '?', '#']).take(2).collect::<Vec<_>>().join("/")
                    })
                })
        })?;
    if full.split('/').count() != 2 {
        return None;
    }
    let name = item
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(short_name)
        .or_else(|| full.split('/').nth(1).map(short_name))
        .unwrap_or_else(|| full.clone());
    let owner = item
        .get("owner")
        .and_then(|v| v.as_str().or_else(|| v.get("login").and_then(|x| x.as_str())))
        .map(String::from)
        .unwrap_or_else(|| full.split('/').next().unwrap_or("").to_string());
    let url = item
        .get("html_url")
        .or_else(|| item.get("url"))
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| format!("https://github.com/{full}"));
    Some(Listing {
        repo: full,
        name,
        owner,
        avatar: item.get("avatar").or_else(|| item.get("avatar_url")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
        description: item
            .get("description")
            .or_else(|| item.get("desc"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        url,
        stars: item.get("stars").or_else(|| item.get("stargazers_count")).and_then(|v| v.as_i64()).unwrap_or(0),
    })
}

fn github_source_listing(source: &str) -> Option<Result<CommunityPage, String>> {
    let lower = source.to_lowercase();
    if !lower.contains("github.com/") {
        return None;
    }
    let rest = source.split("github.com/").nth(1)?.split(['?', '#']).next()?.trim_matches('/');
    let segments: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return Some(Err("无效的 GitHub 链接".into()));
    }
    // https://github.com/topics/<topic>
    if segments[0] == "topics" && segments.len() >= 2 {
        let q = format!("topic:{} archived:false", segments[1]);
        return Some(search_listings(&q, 1));
    }
    // https://github.com/search?q=...
    if segments[0] == "search" {
        if let Ok(url) = url::Url::parse(source) {
            for (key, value) in url.query_pairs() {
                if key == "q" && !value.trim().is_empty() {
                    return Some(search_listings(value.trim(), 1));
                }
            }
        }
        return Some(Err("GitHub 搜索链接缺少 q 参数".into()));
    }
    // owner/repo(.git)
    if segments.len() == 2 {
        let repo = format!("{}/{}", segments[0], segments[1].trim_end_matches(".git"));
        return Some(repo_listing(&repo).map(|one| CommunityPage { listings: vec![one], more: false }));
    }
    // owner: all public repositories of a user or organisation.
    if segments.len() == 1 {
        #[derive(Deserialize)]
        struct Repo {
            full_name: String,
            name: String,
            #[serde(default)]
            description: Option<String>,
            html_url: String,
            #[serde(default)]
            stargazers_count: i64,
            owner: RepoOwner,
        }
        #[derive(Deserialize)]
        struct RepoOwner {
            login: String,
            #[serde(default)]
            avatar_url: String,
        }
        let url = format!(
            "https://api.github.com/users/{}/repos?per_page={}&page=1&sort=updated",
            segments[0], COMMUNITY_PER_PAGE
        );
        return Some(github_json::<Vec<Repo>>(&url).map(|repos| CommunityPage {
            listings: repos
                .into_iter()
                .map(|r| Listing {
                    repo: r.full_name,
                    name: short_name(&r.name),
                    owner: r.owner.login,
                    avatar: r.owner.avatar_url,
                    description: r.description.unwrap_or_default(),
                    url: r.html_url,
                    stars: r.stargazers_count,
                })
                .collect(),
            more: false,
        }));
    }
    Some(Err("暂不支持这种 GitHub 链接，请使用仓库、用户、topic 或 search 链接".into()))
}

fn generic_source_listing(source: &str) -> Result<CommunityPage, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).user_agent("jiyin").build();
    let text = agent
        .get(source)
        .call()
        .map_err(|e| format!("访问失败: {e}"))?
        .into_string()
        .map_err(|e| format!("读取失败: {e}"))?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("不是有效的 JSON: {e}"))?;
    let array = value
        .get("plugins")
        .or_else(|| value.get("items"))
        .or_else(|| value.get("repos"))
        .and_then(|v| v.as_array())
        .or_else(|| value.as_array())
        .ok_or_else(|| "JSON 中没有 plugins / items 列表".to_string())?;
    let mut listings = Vec::new();
    for item in array {
        if let Some(listing) = github_repo_from_value(item) {
            if !listings.iter().any(|l: &Listing| l.repo.eq_ignore_ascii_case(&listing.repo)) {
                listings.push(listing);
            }
        }
    }
    Ok(CommunityPage { listings, more: false })
}

/// Loads one user-added Audio/Script community link. Supports GitHub repo,
/// user/org, topics and search links, plus generic JSON plugin indexes.
pub fn source_page(source: &str, query: &str, page: i64) -> Result<CommunityPage, String> {
    let source = source.trim();
    if source.is_empty() {
        return Err("空链接".into());
    }
    let mut result = if let Some(github) = github_source_listing(source) {
        github
    } else {
        generic_source_listing(source)
    }?;
    let q = query.trim().to_lowercase();
    if !q.is_empty() {
        result.listings.retain(|l| {
            l.name.to_lowercase().contains(&q)
                || l.repo.to_lowercase().contains(&q)
                || l.description.to_lowercase().contains(&q)
        });
    }
    let _ = page;
    Ok(result)
}

/// A plugin's name without the app's in front, as repositories tend to be
/// named: `mygo-music-youtube-music` is `youtube-music`.
pub fn short_name(name: &str) -> String {
    let lower = name.to_lowercase();
    let prefix = if lower.starts_with("mygo-music-plugin-") {
        "mygo-music-plugin-"
    } else if lower.starts_with("mygo-music-") {
        "mygo-music-"
    } else {
        return name.to_string();
    };
    let out = &name[prefix.len()..];
    if out.is_empty() {
        name.to_string()
    } else {
        out.to_string()
    }
}

fn urlencode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn github_json<T: for<'de> Deserialize<'de>>(url: &str) -> Result<T, String> {
    let mut request = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(60))
        .user_agent("jiyin")
        .build()
        .get(url)
        .set("Accept", "application/vnd.github+json");
    if let Some(token) = github_token() {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    let response = request.call();
    let response = match response {
        Ok(r) => r,
        Err(ureq::Error::Status(status, r)) => {
            return Err(format!("GitHub answered {status}: {}", r.status_text()))
        }
        Err(err) => return Err(format!("GitHub is unreachable: {err}")),
    };
    response
        .into_json()
        .map_err(|err| format!("GitHub's answer isn't what it should be: {err}"))
}

/// The listener's own token for GitHub, if they have one, which allows more
/// requests an hour.
pub fn github_token() -> Option<String> {
    let token = std::env::var("GITHUB_TOKEN")
        .or_else(|_| std::env::var("GH_TOKEN"))
        .unwrap_or_default();
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_drop_the_app_prefix() {
        assert_eq!(short_name("mygo-music-youtube-music"), "youtube-music");
        assert_eq!(short_name("mygo-music-plugin-spotify"), "spotify");
        assert_eq!(short_name("other"), "other");
    }
}
