//! Optional logo and industry lookup for new Moscow Exchange listings.

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{anyhow, ensure, Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use reqwest::{redirect::Policy, Client, Url};
use resvg::{tiny_skia, usvg};
use scraper::{ElementRef, Html, Selector};

use super::{AssetLogo, MAX_ASSET_LOGO_DIMENSION};

const LISTING: &str = "https://www.finrange.com/ru/company/MOEX";
const LOGO_PATH: &str = "/storage/companies/logo/";
const MAX_LISTING_BYTES: usize = 2 * 1024 * 1024;
const MAX_INPUT_LOGO_BYTES: usize = 256 * 1024;
pub const INDUSTRY_TAXONOMY: &str = "industries_gics";

static TABLE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("table").expect("valid table selector"));
static ROW: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("tr").expect("valid row selector"));
static LINK: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("a[href]").expect("valid link selector"));
static IMAGE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("img").expect("valid image selector"));

pub struct FinrangeClient {
    http: Client,
}

#[derive(Default)]
pub struct FinrangeDetails {
    pub logo: Option<AssetLogo>,
    pub industry_category_id: Option<&'static str>,
}

struct ListingDetails {
    logo: Option<Url>,
    industry_category_id: Option<&'static str>,
}

impl FinrangeClient {
    pub fn new() -> Result<Self> {
        let http = wealthfolio_http::client_builder()
            .timeout(Duration::from_secs(8))
            .redirect(Policy::none())
            .user_agent("Stock Portfolio")
            .build()?;
        Ok(Self { http })
    }

    pub async fn lookup(
        &self,
        asset_id: &str,
        symbol: &str,
        want_logo: bool,
        want_industry: bool,
    ) -> Result<FinrangeDetails> {
        let ticker = normalize_ticker(symbol).context("invalid MOEX ticker")?;
        let mut url = Url::parse(LISTING)?;
        url.query_pairs_mut().append_pair("search", &ticker);
        let body = self.get_bytes(url.clone(), MAX_LISTING_BYTES).await?;
        let Some(listing) = parse_listing(std::str::from_utf8(&body)?, &url, &ticker) else {
            return Ok(FinrangeDetails::default());
        };

        let logo = match listing.logo.filter(|_| want_logo) {
            Some(url) => match self.download_logo(asset_id, url).await {
                Ok(logo) => Some(logo),
                Err(_) => {
                    log::debug!("Finrange logo could not be downloaded or converted");
                    None
                }
            },
            None => None,
        };
        Ok(FinrangeDetails {
            logo,
            industry_category_id: if want_industry {
                listing.industry_category_id
            } else {
                None
            },
        })
    }

    async fn get_bytes(&self, url: Url, limit: usize) -> Result<Vec<u8>> {
        let mut response = self.http.get(url).send().await?;
        ensure!(
            response.status().is_success(),
            "Finrange returned {}",
            response.status()
        );
        ensure!(
            response
                .content_length()
                .is_none_or(|length| length <= limit as u64),
            "Finrange response exceeds the size limit"
        );
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                chunk.len() <= limit - body.len(),
                "Finrange response exceeds the size limit"
            );
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    async fn download_logo(&self, asset_id: &str, url: Url) -> Result<AssetLogo> {
        let is_svg = url.path().ends_with(".svg");
        let body = self.get_bytes(url, MAX_INPUT_LOGO_BYTES).await?;
        let asset_id = asset_id.to_string();
        tokio::task::spawn_blocking(move || {
            if is_svg {
                let png = render_svg(&body)?;
                return Ok(AssetLogo::from_base64(
                    &asset_id,
                    &BASE64_STANDARD.encode(png),
                )?);
            }
            let logo = AssetLogo::from_base64(&asset_id, &BASE64_STANDARD.encode(&body))?;
            tiny_skia::Pixmap::decode_png(&body).context("invalid Finrange PNG")?;
            Ok(logo)
        })
        .await?
    }
}

pub fn normalize_ticker(symbol: &str) -> Option<String> {
    let symbol = symbol.trim();
    (!symbol.is_empty()
        && symbol.len() <= 32
        && symbol.bytes().any(|byte| byte.is_ascii_alphanumeric())
        && symbol
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')))
    .then(|| symbol.to_ascii_uppercase())
}

fn text(element: ElementRef<'_>) -> String {
    element
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

fn cells(row: ElementRef<'_>) -> impl Iterator<Item = ElementRef<'_>> {
    row.children()
        .filter_map(ElementRef::wrap)
        .filter(|child| matches!(child.value().name(), "td" | "th"))
}

fn parse_listing(html: &str, base: &Url, ticker: &str) -> Option<ListingDetails> {
    let document = Html::parse_document(html);
    for table in document.select(&TABLE) {
        let mut rows = table.select(&ROW);
        let Some((company_index, exchange_index, industry_index)) = rows.find_map(|row| {
            let headers = cells(row)
                .map(|cell| text(cell).to_lowercase())
                .collect::<Vec<_>>();
            let column = |label| headers.iter().position(|header| header == label);
            Some((
                column("название компании")?,
                column("биржа")?,
                column("отрасль")?,
            ))
        }) else {
            continue;
        };

        // A fuzzy match in the first result must not assign another company's data.
        let first = rows.find(|row| cells(*row).any(|cell| cell.value().name() == "td"))?;
        let result = cells(first).collect::<Vec<_>>();
        let company = *result.get(company_index)?;
        if !text(*result.get(exchange_index)?).eq_ignore_ascii_case("MOEX")
            || !company
                .select(&LINK)
                .filter_map(|link| link.value().attr("href"))
                .any(|href| {
                    base.join(href).is_ok_and(|url| {
                        same_site(&url, base)
                            && url
                                .path()
                                .trim_end_matches('/')
                                .eq_ignore_ascii_case(&format!("/ru/company/MOEX/{ticker}"))
                    })
                })
        {
            return None;
        }

        let logo = company
            .select(&IMAGE)
            .flat_map(|image| {
                ["data-src", "src"]
                    .into_iter()
                    .filter_map(move |attr| image.value().attr(attr))
            })
            .filter_map(|src| base.join(src).ok())
            .find(|url| {
                same_site(url, base)
                    && url.path().starts_with(LOGO_PATH)
                    && (url.path().ends_with(".svg") || url.path().ends_with(".png"))
            });
        let industry_category_id = result
            .get(industry_index)
            .and_then(|cell| industry_category(&text(*cell)));
        return Some(ListingDetails {
            logo,
            industry_category_id,
        });
    }
    None
}

fn same_site(url: &Url, base: &Url) -> bool {
    url.origin() == base.origin() && url.username().is_empty() && url.password().is_none()
}

fn industry_category(industry: &str) -> Option<&'static str> {
    Some(match industry.to_lowercase().as_str() {
        "переработка и сбыт нефти и газа"
        | "поиск, добыча нефти и газа"
        | "уголь и другие виды топлива"
        | "хранение и транспортировка нефти и газа" => "101020",
        "специализированная химическая продукция"
        | "товарные химикаты"
        | "удобрения и сельскохозяйственные химикаты"
        | "химическая промышленность" => "151010",
        "строительные материалы" => "151020",
        "алюминиевая промышленность"
        | "драгоценные металлы и минералы"
        | "золотодобывающая промышленность"
        | "металлы и добыча"
        | "сталелитейная промышленность" => "151040",
        "лесные товары" => "151050",
        "аэрокосмическая и оборонная промышленность" => {
            "201010"
        }
        "машинное оборудование" | "специализированное промышленное оборудование" => {
            "201060"
        }
        "авиакомпании" => "203020",
        "морские грузоперевозки" | "морские перевозки" => {
            "203030"
        }
        "автомобильные грузоперевозки" => "203040",
        "автомобили" => "251020",
        "бытовые товары длительного пользования" | "домостроение" => {
            "252010"
        }
        "текстиль, одежда и предметы роскоши" => "252030",
        "гостиницы, рестораны и досуг" => "253010",
        "интернет торговля" => "255030",
        "аптечные сети" | "продуктовая розница" | "продуктовые ритейлеры" => {
            "301010"
        }
        "напитки" => "302010",
        "продукты питания" | "сельскохозяйственная продукция" => {
            "302020"
        }
        "медицинские учреждения" | "поставщики медицинских услуг" => {
            "351020"
        }
        "биотехнологии" => "352010",
        "банки" | "диверсифицированные банки" => "401010",
        "финансовые услуги" => "402010",
        "потребительские финансы" => "402020",
        "банки по управлению активами и депозитарные услуги" | "рынки капитала" => {
            "402030"
        }
        "страхование" | "страховые брокеры" => "403010",
        "интернет-услуги" => "451020",
        "программное обеспечение" => "451030",
        "электронные компоненты" => "452030",
        "телекоммуникационные услуги" => "501010",
        "услуги беспроводной связи" => "501020",
        "кабельное и спутниковое" => "502010",
        "электроэнергетика" => "551010",
        "газоснабжение" => "551020",
        "управление недвижимостью" => "602010",
        _ => return None,
    })
}

fn render_svg(bytes: &[u8]) -> Result<Vec<u8>> {
    let options = usvg::Options {
        // The downloaded SVG is self-contained. It may not read local files or load other images.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(std::str::from_utf8(bytes)?, &options)?;
    let image_size = tree.size();
    let dimension = MAX_ASSET_LOGO_DIMENSION as f32;
    let scale = dimension / image_size.width().max(image_size.height());
    ensure!(scale.is_finite(), "invalid Finrange SVG dimensions");
    let dx = (dimension - scale * image_size.width()) / 2.0;
    let dy = (dimension - scale * image_size.height()) / 2.0;
    let mut image = tiny_skia::Pixmap::new(MAX_ASSET_LOGO_DIMENSION, MAX_ASSET_LOGO_DIMENSION)
        .ok_or_else(|| anyhow!("could not allocate logo canvas"))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy),
        &mut image.as_mut(),
    );
    ensure!(
        image
            .data()
            .iter()
            .skip(3)
            .step_by(4)
            .any(|&alpha| alpha != 0),
        "empty Finrange SVG"
    );
    Ok(image.encode_png()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(symbol: &str, logo: &str, industry: &str) -> String {
        format!(
            r#"<tr><td><a href="/ru/company/MOEX/{symbol}"><img src="{logo}">Компания <span>{symbol}</span></a></td>
                <td>MOEX</td><td>Энергетика</td><td><a>{industry}</a></td></tr>"#
        )
    }

    fn table(rows: &str) -> String {
        format!(
            "<table><thead><tr><th>Название компании</th><th>Биржа</th><th>Сектор</th><th>Отрасль</th></tr></thead>
             <tbody>{rows}</tbody></table>"
        )
    }

    #[test]
    fn takes_the_logo_and_industry_from_the_first_matching_listing() {
        let rows = row(
            "GAZP",
            "/storage/companies/logo/svg/MOEX_GAZP.svg",
            "Поиск, добыча&nbsp;нефти и газа",
        ) + &row("LKOH", "/storage/companies/logo/svg/MOEX_LKOH.svg", "Банки");
        let result = parse_listing(&table(&rows), &Url::parse(LISTING).unwrap(), "GAZP").unwrap();
        assert_eq!(
            result.logo.unwrap().as_str(),
            "https://www.finrange.com/storage/companies/logo/svg/MOEX_GAZP.svg"
        );
        assert_eq!(result.industry_category_id, Some("101020"));
    }

    #[test]
    fn rejects_a_fuzzy_first_row_even_if_the_next_ticker_is_exact() {
        let rows = row("SBERP", "", "Банки") + &row("SBER", "", "Банки");
        let base = Url::parse(LISTING).unwrap();
        assert!(parse_listing(&table(&rows), &base, "SBER").is_none());
        assert!(parse_listing(
            &table(&row("GAZP", "", "Банки")).replace("<td>MOEX</td>", "<td>NYSE</td>"),
            &base,
            "GAZP"
        )
        .is_none());
        assert!(parse_listing(&table(""), &base, "SBER").is_none());
    }

    #[test]
    fn checks_logo_origin_and_maps_industry_independently() {
        let base = Url::parse(LISTING).unwrap();
        for logo in [
            "https://example.com/storage/companies/logo/svg/MOEX_GAZP.svg",
            "https://www.finrange.com@elsewhere.test/storage/companies/logo/MOEX_GAZP.png",
            "http://www.finrange.com/storage/companies/logo/MOEX_GAZP.png",
            "/storage/countries/ru.png",
        ] {
            let result =
                parse_listing(&table(&row("GAZP", logo, "Газоснабжение")), &base, "GAZP").unwrap();
            assert!(result.logo.is_none());
            assert_eq!(result.industry_category_id, Some("551020"));
        }
        let result = parse_listing(
            &table(&row(
                "GAZP",
                "/storage/companies/logo/svg/MOEX_GAZP.svg",
                "Новая отрасль",
            )),
            &base,
            "GAZP",
        )
        .unwrap();
        assert!(result.logo.is_some());
        assert!(result.industry_category_id.is_none());
    }

    #[test]
    fn renders_a_self_contained_svg_as_a_valid_square_png() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50">
            <rect width="100" height="50" fill="#038"/>
        </svg>"##;
        let png = render_svg(svg).unwrap();
        let logo = AssetLogo::from_base64("gazp", &BASE64_STANDARD.encode(png)).unwrap();
        assert_eq!((logo.width, logo.height), (256, 256));

        assert!(render_svg(b"<html>Forbidden</html>").is_err());
        let external = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20">
            <image href="file:///not-an-image.png" width="20" height="20"/>
        </svg>"#;
        assert!(render_svg(external).is_err());
    }
}
