//! The English names of countries, for those the game has no English text for.
//!
//! The names are those of Natural Earth (public domain), a few as the game or most maps
//! have them (`Türkiye`, `China`).

use crate::CountryDef;
use std::collections::HashMap;

/// Names by ISO 3166-1 code of three letters, in the order of the codes.
const NAMES: [(&str, &str); 240] = [
    ("abw", "Aruba"),
    ("afg", "Afghanistan"),
    ("ago", "Angola"),
    ("aia", "Anguilla"),
    ("ala", "Åland"),
    ("alb", "Albania"),
    ("and", "Andorra"),
    ("are", "United Arab Emirates"),
    ("arg", "Argentina"),
    ("arm", "Armenia"),
    ("asm", "American Samoa"),
    ("ata", "Antarctica"),
    ("atf", "French Southern and Antarctic Lands"),
    ("atg", "Antigua and Barbuda"),
    ("aus", "Australia"),
    ("aut", "Austria"),
    ("aze", "Azerbaijan"),
    ("bdi", "Burundi"),
    ("bel", "Belgium"),
    ("ben", "Benin"),
    ("bfa", "Burkina Faso"),
    ("bgd", "Bangladesh"),
    ("bgr", "Bulgaria"),
    ("bhr", "Bahrain"),
    ("bhs", "Bahamas"),
    ("bih", "Bosnia and Herzegovina"),
    ("blm", "Saint Barthélemy"),
    ("blr", "Belarus"),
    ("blz", "Belize"),
    ("bmu", "Bermuda"),
    ("bol", "Bolivia"),
    ("bra", "Brazil"),
    ("brb", "Barbados"),
    ("brn", "Brunei"),
    ("btn", "Bhutan"),
    ("bwa", "Botswana"),
    ("caf", "Central African Republic"),
    ("can", "Canada"),
    ("che", "Switzerland"),
    ("chl", "Chile"),
    ("chn", "China"),
    ("civ", "Ivory Coast"),
    ("cmr", "Cameroon"),
    ("cod", "DR Congo"),
    ("cog", "Congo"),
    ("cok", "Cook Islands"),
    ("col", "Colombia"),
    ("com", "Comoros"),
    ("cpv", "Cape Verde"),
    ("cri", "Costa Rica"),
    ("cub", "Cuba"),
    ("cuw", "Curaçao"),
    ("cym", "Cayman Islands"),
    ("cyp", "Cyprus"),
    ("cze", "Czech Republic"),
    ("deu", "Germany"),
    ("dji", "Djibouti"),
    ("dma", "Dominica"),
    ("dnk", "Denmark"),
    ("dom", "Dominican Republic"),
    ("dza", "Algeria"),
    ("ecu", "Ecuador"),
    ("egy", "Egypt"),
    ("eri", "Eritrea"),
    ("esh", "Western Sahara"),
    ("esp", "Spain"),
    ("est", "Estonia"),
    ("eth", "Ethiopia"),
    ("fin", "Finland"),
    ("fji", "Fiji"),
    ("flk", "Falkland Islands"),
    ("fra", "France"),
    ("fro", "Faroe Islands"),
    ("fsm", "Micronesia"),
    ("gab", "Gabon"),
    ("gbr", "United Kingdom"),
    ("geo", "Georgia"),
    ("ggy", "Guernsey"),
    ("gha", "Ghana"),
    ("gib", "Gibraltar"),
    ("gin", "Guinea"),
    ("gmb", "Gambia"),
    ("gnb", "Guinea-Bissau"),
    ("gnq", "Equatorial Guinea"),
    ("grc", "Greece"),
    ("grd", "Grenada"),
    ("grl", "Greenland"),
    ("gtm", "Guatemala"),
    ("gum", "Guam"),
    ("guy", "Guyana"),
    ("hkg", "Hong Kong"),
    ("hmd", "Heard Island and McDonald Islands"),
    ("hnd", "Honduras"),
    ("hrv", "Croatia"),
    ("hti", "Haiti"),
    ("hun", "Hungary"),
    ("idn", "Indonesia"),
    ("imn", "Isle of Man"),
    ("ind", "India"),
    ("iot", "British Indian Ocean Territory"),
    ("irl", "Ireland"),
    ("irn", "Iran"),
    ("irq", "Iraq"),
    ("isl", "Iceland"),
    ("isr", "Israel"),
    ("ita", "Italy"),
    ("jam", "Jamaica"),
    ("jey", "Jersey"),
    ("jor", "Jordan"),
    ("jpn", "Japan"),
    ("kaz", "Kazakhstan"),
    ("ken", "Kenya"),
    ("kgz", "Kyrgyzstan"),
    ("khm", "Cambodia"),
    ("kir", "Kiribati"),
    ("kna", "Saint Kitts and Nevis"),
    ("kor", "South Korea"),
    ("kwt", "Kuwait"),
    ("lao", "Laos"),
    ("lbn", "Lebanon"),
    ("lbr", "Liberia"),
    ("lby", "Libya"),
    ("lca", "Saint Lucia"),
    ("lie", "Liechtenstein"),
    ("lka", "Sri Lanka"),
    ("lso", "Lesotho"),
    ("ltu", "Lithuania"),
    ("lux", "Luxembourg"),
    ("lva", "Latvia"),
    ("mac", "Macau"),
    ("maf", "Saint Martin"),
    ("mar", "Morocco"),
    ("mco", "Monaco"),
    ("mda", "Moldova"),
    ("mdg", "Madagascar"),
    ("mdv", "Maldives"),
    ("mex", "Mexico"),
    ("mhl", "Marshall Islands"),
    ("mkd", "North Macedonia"),
    ("mli", "Mali"),
    ("mlt", "Malta"),
    ("mmr", "Myanmar"),
    ("mne", "Montenegro"),
    ("mng", "Mongolia"),
    ("mnp", "Northern Mariana Islands"),
    ("moz", "Mozambique"),
    ("mrt", "Mauritania"),
    ("msr", "Montserrat"),
    ("mus", "Mauritius"),
    ("mwi", "Malawi"),
    ("mys", "Malaysia"),
    ("nam", "Namibia"),
    ("ncl", "New Caledonia"),
    ("ner", "Niger"),
    ("nfk", "Norfolk Island"),
    ("nga", "Nigeria"),
    ("nic", "Nicaragua"),
    ("niu", "Niue"),
    ("nld", "Netherlands"),
    ("nor", "Norway"),
    ("npl", "Nepal"),
    ("nru", "Nauru"),
    ("nzl", "New Zealand"),
    ("omn", "Oman"),
    ("pak", "Pakistan"),
    ("pan", "Panama"),
    ("pcn", "Pitcairn Islands"),
    ("per", "Peru"),
    ("phl", "Philippines"),
    ("plw", "Palau"),
    ("png", "Papua New Guinea"),
    ("pol", "Poland"),
    ("pri", "Puerto Rico"),
    ("prk", "North Korea"),
    ("prt", "Portugal"),
    ("pry", "Paraguay"),
    ("pse", "Palestine"),
    ("pyf", "French Polynesia"),
    ("qat", "Qatar"),
    ("rou", "Romania"),
    ("rus", "Russia"),
    ("rwa", "Rwanda"),
    ("sau", "Saudi Arabia"),
    ("sdn", "Sudan"),
    ("sen", "Senegal"),
    ("sgp", "Singapore"),
    ("sgs", "South Georgia and the South Sandwich Islands"),
    ("shn", "Saint Helena"),
    ("sjm", "Svalbard"),
    ("slb", "Solomon Islands"),
    ("sle", "Sierra Leone"),
    ("slv", "El Salvador"),
    ("smr", "San Marino"),
    ("som", "Somalia"),
    ("spm", "Saint Pierre and Miquelon"),
    ("srb", "Serbia"),
    ("ssd", "South Sudan"),
    ("stp", "São Tomé and Príncipe"),
    ("sur", "Suriname"),
    ("svk", "Slovakia"),
    ("svn", "Slovenia"),
    ("swe", "Sweden"),
    ("swz", "Eswatini"),
    ("sxm", "Sint Maarten"),
    ("syc", "Seychelles"),
    ("syr", "Syria"),
    ("tca", "Turks and Caicos Islands"),
    ("tcd", "Chad"),
    ("tgo", "Togo"),
    ("tha", "Thailand"),
    ("tjk", "Tajikistan"),
    ("tkm", "Turkmenistan"),
    ("tls", "East Timor"),
    ("ton", "Tonga"),
    ("tto", "Trinidad and Tobago"),
    ("tun", "Tunisia"),
    ("tur", "Türkiye"),
    ("tuv", "Tuvalu"),
    ("twn", "Taiwan"),
    ("tza", "Tanzania"),
    ("uga", "Uganda"),
    ("ukr", "Ukraine"),
    ("umi", "United States Minor Outlying Islands"),
    ("ury", "Uruguay"),
    ("usa", "United States"),
    ("uzb", "Uzbekistan"),
    ("vat", "Vatican City"),
    ("vct", "Saint Vincent and the Grenadines"),
    ("ven", "Venezuela"),
    ("vgb", "British Virgin Islands"),
    ("vir", "United States Virgin Islands"),
    ("vnm", "Vietnam"),
    ("vut", "Vanuatu"),
    ("wlf", "Wallis and Futuna"),
    ("wsm", "Samoa"),
    ("xxk", "Kosovo"),
    ("yem", "Yemen"),
    ("zaf", "South Africa"),
    ("zmb", "Zambia"),
    ("zwe", "Zimbabwe"),
];

/// Gives each country its English name by its code. One that shares its code with another
/// gets none: map mods give the code of a country to its islands and to places they make up.
pub fn name_by_iso_code(countries: &mut [CountryDef]) {
    let mut with_code: HashMap<String, usize> = HashMap::new();
    for code in countries.iter().filter_map(|c| c.iso_code.clone()) {
        *with_code.entry(code).or_default() += 1;
    }
    for country in countries {
        let code = country.iso_code.as_deref();
        country.english_name = code
            .filter(|code| with_code.get(*code) == Some(&1))
            .and_then(|code| NAMES.binary_search_by_key(&code, |(of, _)| of).ok())
            .map(|at| NAMES[at].1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_country_defs;

    #[test]
    fn the_codes_are_in_order_and_each_is_there_once() {
        assert!(NAMES.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert!(
            NAMES
                .iter()
                .all(|(code, name)| code.len() == 3 && !name.is_empty())
        );
    }

    #[test]
    fn a_country_without_an_english_text_is_named_by_its_code() {
        let country = |key: &str, name: &str, code: &str| {
            format!(
                "country_data : country.data.{key}\n{{\n name: \"{name}\"\n name_localized: \"@@{key}@@\"\n iso_country_code: {code}\n pos: (1, 0, 2)\n}}\n"
            )
        };
        let text = [
            country("kazakhstan", "Казахстан", "kaz"),
            country("finland", "Suomi", "fin"),
            country("spain", "España", "esp"),
            country("islands", "Canarias", "esp"),
            country("winter", "Winterland", "xl"),
        ]
        .concat();
        let mut countries = parse_country_defs(&text);
        name_by_iso_code(&mut countries);
        // The text of the game comes first.
        let l10n = HashMap::from([("finland".to_owned(), "FINLAND".to_owned())]);
        let names: Vec<&str> = countries.iter().map(|c| c.display_name(&l10n)).collect();
        assert_eq!(
            names,
            ["Kazakhstan", "FINLAND", "España", "Canarias", "Winterland"]
        );
    }
}
