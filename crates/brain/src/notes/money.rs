//! The bank book. An amount is a whole number of the smallest coin, and is never rounded.

use jiff::civil::Date;
use shared::parts::{Account, Balance, Bill, Budget, Currency, Goal, Kept, Paid, Spent};

use super::set::{Keeps, Of, Set, is_same};

/// The ones without the usual two digits after the point.
const NONE_AFTER: &[&str] = &[
    "BIF", "CLP", "DJF", "GNF", "ISK", "JPY", "KMF", "KRW", "PYG", "RWF", "UGX", "UYI", "VND",
    "VUV", "XAF", "XOF", "XPF",
];
const THREE_AFTER: &[&str] = &["BHD", "IQD", "JOD", "KWD", "LYD", "OMR", "TND"];

pub fn digits(currency: Option<&str>) -> u8 {
    match currency {
        Some(code) if NONE_AFTER.contains(&code) => 0,
        Some(code) if THREE_AFTER.contains(&code) => 3,
        _ => 2,
    }
}

/// `12.5`, `-3,20` or `7`. None when it says more than the coins can.
pub fn amount(text: &str, digits: u8) -> Option<i64> {
    let text = text.trim();
    let (sign, text) = match text.strip_prefix(['-', '−']) {
        Some(rest) => (-1, rest.trim_start()),
        None => (1, text.strip_prefix('+').unwrap_or(text).trim_start()),
    };
    let (whole, after) = text.split_once(['.', ',']).unwrap_or((text, ""));
    let is_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if (whole.is_empty() && after.is_empty()) || !is_digits(whole) || !is_digits(after) {
        return None;
    }
    let after = after.trim_end_matches('0');
    if after.len() > usize::from(digits) {
        return None;
    }
    let all = format!("{whole}{after:0<long$}", long = usize::from(digits));
    let all: i64 = if all.is_empty() { 0 } else { all.parse().ok()? };
    Some(sign * all)
}

pub fn shown(amount: i64, digits: u8) -> String {
    let long = usize::from(digits);
    let sign = if amount < 0 { "-" } else { "" };
    let all = format!("{:0>long$}", amount.unsigned_abs(), long = long + 1);
    let (whole, after) = all.split_at(all.len() - long);
    if after.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{after}")
    }
}

impl Of<'_> {
    fn amount(&self, name: &str) -> Option<i64> {
        amount(self.set.one(name)?, self.digits)
    }
}

impl Keeps for Currency {
    const PATH: &'static [&'static str] = &["money"];
    const NAMES: &'static [&'static str] = &["currency"];

    fn read(of: &Of) -> Option<Self> {
        let code = of.set.one("currency")?.trim().to_uppercase();
        is_currency(&code).then_some(Self { code })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        (
            Set::default().put("currency", self.code.to_uppercase()),
            None,
        )
    }
}

pub fn is_currency(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_alphabetic())
}

impl Keeps for Account {
    const PATH: &'static [&'static str] = &["money", "accounts"];
    const NAMES: &'static [&'static str] = &["name", "began"];

    fn read(of: &Of) -> Option<Self> {
        let began = match of.set.one("began") {
            Some(_) => of.amount("began")?,
            None => 0,
        };
        Some(Self {
            name: of.set.name("name")?,
            began,
        })
    }

    fn write(&self, digits: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("name", &self.name)
            .put("began", shown(self.began, digits));
        (set, None)
    }
}

impl Keeps for Paid {
    const PATH: &'static [&'static str] = &["money", "paid"];
    const NAMES: &'static [&'static str] = &["account", "amount", "for", "note", "to"];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            day: of.day?,
            account: of.set.own("account").unwrap_or_default(),
            amount: of.amount("amount")?,
            what_for: of.set.own("for"),
            note: of.set.own("note"),
            to: of.set.own("to"),
        })
    }

    fn write(&self, digits: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("account", &self.account)
            .put("amount", shown(self.amount, digits))
            .maybe("for", self.what_for.as_ref())
            .maybe("note", self.note.as_ref())
            .maybe("to", self.to.as_ref());
        (set, Some(self.day))
    }
}

impl Keeps for Budget {
    const PATH: &'static [&'static str] = &["money", "budgets"];
    const NAMES: &'static [&'static str] = &["for", "month", "colour"];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            what_for: of.set.own("for")?,
            a_month: of.amount("month")?,
            colour: of.set.read("colour"),
        })
    }

    fn write(&self, digits: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("for", &self.what_for)
            .put("month", shown(self.a_month, digits))
            .maybe("colour", self.colour);
        (set, None)
    }
}

impl Keeps for Goal {
    const PATH: &'static [&'static str] = &["money", "goals"];
    const NAMES: &'static [&'static str] = &["name", "amount", "saved"];

    fn read(of: &Of) -> Option<Self> {
        let saved = match of.set.one("saved") {
            Some(_) => of.amount("saved")?,
            None => 0,
        };
        Some(Self {
            name: of.set.name("name")?,
            amount: of.amount("amount")?,
            saved,
        })
    }

    fn write(&self, digits: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("name", &self.name)
            .put("amount", shown(self.amount, digits))
            .put("saved", shown(self.saved, digits));
        (set, None)
    }
}

/// The first day it was for. The 31st stays the 31st, also after a month that is too short.
pub const ANCHOR: &str = "began";

impl Keeps for Bill {
    const PATH: &'static [&'static str] = &["money", "bills"];
    const NAMES: &'static [&'static str] = &["name", "amount", "account", "for", "every", ANCHOR];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            name: of.set.name("name")?,
            amount: of.amount("amount")?,
            account: of.set.own("account").unwrap_or_default(),
            what_for: of.set.own("for"),
            next: of.day?,
            every: of
                .set
                .choice("every")
                .unwrap_or(shared::parts::Every::Month),
        })
    }

    fn write(&self, digits: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("name", &self.name)
            .put("amount", shown(self.amount, digits))
            .put("account", &self.account)
            .maybe("for", self.what_for.as_ref())
            .choose("every", Some(self.every))
            .put(ANCHOR, self.next);
        (set, Some(self.next))
    }
}

pub fn balances(accounts: Vec<Kept<Account>>, paid: &[Kept<Paid>]) -> Vec<Balance> {
    accounts
        .into_iter()
        .map(|account| {
            let name = &account.is.name;
            let moved = paid.iter().map(|Kept { is, .. }| {
                let to = is.to.as_ref().is_some_and(|to| is_same(to, name));
                let out = if is_same(&is.account, name) {
                    is.amount
                } else {
                    0
                };
                out - if to { is.amount } else { 0 }
            });
            let now = account.is.began + moved.sum::<i64>();
            Balance { account, now }
        })
        .collect()
}

/// This month's, and what is left of them all.
pub fn budgets(
    budgets: Vec<Kept<Budget>>,
    paid: &[Kept<Paid>],
    today: Date,
) -> (Vec<Spent>, Option<i64>) {
    let month = today.first_of_month()..=today.last_of_month();
    let spent = |what_for: &str| -> i64 {
        let of = |paid: &&Kept<Paid>| {
            let is = &paid.is;
            let is_for = is
                .what_for
                .as_ref()
                .is_some_and(|this| is_same(this, what_for));
            is_for && is.to.is_none() && month.contains(&is.day)
        };
        // What came back, such as a refund, counts too.
        -paid
            .iter()
            .filter(of)
            .map(|paid| paid.is.amount)
            .sum::<i64>()
    };
    let spent: Vec<Spent> = budgets
        .into_iter()
        .map(|budget| Spent {
            spent: spent(&budget.is.what_for),
            budget,
        })
        .collect();
    let left = spent
        .iter()
        .map(|one| one.budget.is.a_month - one.spent)
        .sum();
    let left = (!spent.is_empty()).then_some(left);
    (spent, left)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn kept<T>(is: T) -> Kept<T> {
        Kept { id: "a".into(), is }
    }

    fn paid(day: Date, account: &str, amount: i64, what_for: &str, to: Option<&str>) -> Kept<Paid> {
        kept(Paid {
            day,
            account: account.into(),
            amount,
            what_for: (!what_for.is_empty()).then(|| what_for.into()),
            note: None,
            to: to.map(Into::into),
        })
    }

    #[test]
    fn an_amount_is_read_and_shown_to_the_coin() {
        for (text, digits, right) in [
            ("12.5", 2, Some(1250)),
            ("-3,20", 2, Some(-320)),
            ("−0.05", 2, Some(-5)),
            ("7", 0, Some(7)),
            (".5", 2, Some(50)),
            ("1.500", 2, Some(150)),
            ("1.234", 3, Some(1234)),
            ("1.234", 2, None),
            ("1.5", 0, None),
            ("", 2, None),
            ("-", 2, None),
            ("1e3", 2, None),
            ("99999999999999999999", 2, None),
        ] {
            assert_eq!(amount(text, digits), right, "{text}");
        }
        for (coins, digits, right) in [
            (1250, 2, "12.50"),
            (-5, 2, "-0.05"),
            (0, 2, "0.00"),
            (7, 0, "7"),
            (1234, 3, "1.234"),
        ] {
            assert_eq!(shown(coins, digits), right);
            assert_eq!(amount(right, digits), Some(coins));
        }
    }

    #[test]
    fn moving_money_is_neither_spent_nor_earned() {
        let day = date(2026, 1, 5);
        let account = |name: &str, began| {
            kept(Account {
                name: name.into(),
                began,
            })
        };
        let paid = [
            paid(day, "Bank", -1000, "Food", None),
            paid(day, "bank", -5000, "", Some("Savings")),
            paid(day, "Bank", 200, "Food", None),
            paid(date(2025, 12, 31), "Bank", -300, "Food", None),
        ];
        let now = balances(vec![account("Bank", 10_000), account("Savings", 0)], &paid);
        assert_eq!([now[0].now, now[1].now], [3900, 5000]);
        let food = kept(Budget {
            what_for: "food".into(),
            a_month: 2000,
            colour: None,
        });
        let (spent, left) = budgets(vec![food], &paid, day);
        assert_eq!((spent[0].spent, left), (800, Some(1200)));
        assert_eq!(budgets(Vec::new(), &paid, day).1, None);
    }
}
