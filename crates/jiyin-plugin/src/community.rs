//! The plugins the community publishes on GitHub, found by the topic MyGo's
//! README asks for, so the same plugins show here.

use serde::Deserialize;
use std::time::Duration;

// All GitHub channels (mirror list, user setting, shared keep-alive agent)
// live in `jiyin-net`; keep re-exports so existing plugin API callers work.
pub use jiyin_net::{github_download_urls, github_mirror, set_github_mirror};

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
/// Shared GitHub Search path for typed community search and user links.
fn search_github(raw_query: &str, page: i64) -> Result<CommunityPage, String> {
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
        urlencode(raw_query.trim())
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

/// Lists the plugins on GitHub that `query` finds, by their names and what they
/// say of themselves, or all of them without one: the most starred first, as
/// the website does.
pub fn community(query: &str, page: i64) -> Result<CommunityPage, String> {
    let q = format!("{} topic:{} archived:false", query.trim(), TOPIC);
    search_github(&q, page)
}

/// Runs a raw GitHub repository search query (`topic:x`, `owner`, keywords…).
pub fn search_listings(search_query: &str, page: i64) -> Result<CommunityPage, String> {
    search_github(search_query, page)
}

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
    let text = jiyin_net::get_text(source, Duration::from_secs(20), 4 * 1024 * 1024)
        .map_err(|e| format!("访问失败: {e}"))?;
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

/// Queries several custom community sources concurrently, preserving the
/// configured order in the returned results so de-duplication stays stable.
pub fn source_pages(sources: &[String], query: &str, page: i64) -> Vec<(String, Result<CommunityPage, String>)> {
    if sources.is_empty() {
        return Vec::new();
    }
    let results: Vec<Result<CommunityPage, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = sources
            .iter()
            .map(|source| {
                let source = source.clone();
                let query = query.to_string();
                scope.spawn(move || source_page(&source, &query, page))
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap_or_else(|_| Err("社区源加载线程异常退出".into())))
            .collect()
    });
    sources
        .iter()
        .cloned()
        .zip(results)
        .collect()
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
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len() * 2);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

fn github_json<T: for<'de> Deserialize<'de>>(url: &str) -> Result<T, String> {
    jiyin_net::github_api_json(url, Duration::from_secs(60)).map_err(|err| err.to_string())
}

/// The listener's own token for GitHub, if they have one, which allows more
/// requests an hour.
pub fn github_token() -> Option<String> {
    jiyin_net::github_token()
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
