use crate::bindings::exports::quack::feedback::reads::{
    self as contract, Account, Number, Piece, Refusal,
};
use crate::bindings::quack::workspace::files::Span;
use crate::stand::{Stand, Unsuited};
use crate::valid::{Lines, Point, Text, Valid};

/// Every piece shown, in the order first shown, with the agent's read of each once given.
#[derive(Debug, Default)]
pub(crate) struct Ledger {
    accounts: Vec<Entry>,
    /// The last observation number given out.
    issued: Number,
}

#[derive(Debug)]
struct Entry {
    piece: Piece,
    read: Option<Read>,
}

#[derive(Debug)]
struct Read {
    overall: Text,
    /// In number order.
    observations: Vec<Observation>,
}

#[derive(Debug)]
struct Observation {
    number: Number,
    lines: Lines,
    text: Text,
    stand: Stand,
}

impl Ledger {
    pub(crate) fn shown(&mut self, piece: Piece) {
        self.entry(piece);
    }

    pub(crate) fn give(&mut self, piece: Piece, draft: Valid) -> contract::Read {
        let at = self.entry(piece);
        let (overall, points) = draft.into_parts();
        let mut earlier = self.accounts[at]
            .read
            .take()
            .map_or(Vec::new(), |read| read.observations);
        let mut observations = Vec::new();
        for point in points {
            match earlier.iter().position(|seen| seen.repeats(&point)) {
                Some(index) => observations.push(earlier.remove(index)),
                None => {
                    self.issued += 1;
                    observations.push(Observation::new(self.issued, point));
                }
            }
        }
        observations.extend(earlier.into_iter().filter(|seen| !seen.stand.standing()));
        observations.sort_by_key(|seen| seen.number);
        let entry = &mut self.accounts[at];
        let read = entry.read.insert(Read {
            overall,
            observations,
        });
        read.report(&entry.piece.span.path)
    }

    pub(crate) fn confirm(&mut self, number: Number) -> Result<(), Refusal> {
        self.change(number, Stand::confirm, Refusal::Unconfirmable)
    }

    pub(crate) fn dismiss(&mut self, number: Number, reason: Option<Text>) -> Result<(), Refusal> {
        self.change(
            number,
            |stand| stand.dismiss(reason),
            Refusal::Undismissable,
        )
    }

    pub(crate) fn restore(&mut self, number: Number) -> Result<(), Refusal> {
        self.change(number, Stand::restore, Refusal::Unrestorable)
    }

    pub(crate) fn awaiting(&mut self, number: Number) -> Result<contract::Observation, Refusal> {
        let (path, seen) = self.find(number)?;
        let report = seen.report(path);
        match seen.stand.awaiting() {
            Ok(()) => Ok(report),
            Err(Unsuited) => Err(Refusal::Unconfirmed(report)),
        }
    }

    pub(crate) fn fulfil(&mut self, number: Number, finding: u32) -> Result<(), Refusal> {
        self.change(number, |stand| stand.fulfil(finding), Refusal::Unconfirmed)
    }

    pub(crate) fn accounts(&self) -> Vec<Account> {
        self.accounts
            .iter()
            .map(|entry| Account {
                piece: entry.piece.clone(),
                read: entry
                    .read
                    .as_ref()
                    .map(|read| read.report(&entry.piece.span.path)),
            })
            .collect()
    }

    /// The index of the piece's entry, made when the piece is new; a piece is known by its span,
    /// and keeps the title it was last shown with.
    fn entry(&mut self, piece: Piece) -> usize {
        match self
            .accounts
            .iter()
            .position(|e| e.piece.span == piece.span)
        {
            Some(at) => {
                self.accounts[at].piece.title = piece.title;
                at
            }
            None => {
                self.accounts.push(Entry { piece, read: None });
                self.accounts.len() - 1
            }
        }
    }

    fn find(&mut self, number: Number) -> Result<(&str, &mut Observation), Refusal> {
        self.accounts
            .iter_mut()
            .find_map(|entry| {
                let path = entry.piece.span.path.as_str();
                let read = entry.read.as_mut()?;
                let seen = read.observations.iter_mut().find(|o| o.number == number)?;
                Some((path, seen))
            })
            .ok_or(Refusal::Unknown(number))
    }

    /// Changes the observation's stand, or refuses with the observation as it stands.
    fn change(
        &mut self,
        number: Number,
        change: impl FnOnce(&mut Stand) -> Result<(), Unsuited>,
        refuse: fn(contract::Observation) -> Refusal,
    ) -> Result<(), Refusal> {
        let (path, seen) = self.find(number)?;
        let before = seen.report(path);
        change(&mut seen.stand).map_err(|Unsuited| refuse(before))
    }
}

impl Read {
    fn report(&self, path: &str) -> contract::Read {
        contract::Read {
            overall: self.overall.as_str().to_owned(),
            observations: self.observations.iter().map(|o| o.report(path)).collect(),
        }
    }
}

impl Observation {
    fn new(number: Number, point: Point) -> Self {
        Self {
            number,
            lines: point.lines(),
            stand: Stand::new(point.kind()),
            text: point.into_text(),
        }
    }

    /// Whether the point says again what this observation says, of the same kind on the same lines.
    fn repeats(&self, point: &Point) -> bool {
        self.stand.kind() == point.kind()
            && self.lines == point.lines()
            && self.text == *point.text()
    }

    fn report(&self, path: &str) -> contract::Observation {
        contract::Observation {
            number: self.number,
            site: Span {
                path: path.to_owned(),
                first: self.lines.first(),
                last: self.lines.last(),
            },
            kind: self.stand.kind(),
            text: self.text.as_str().to_owned(),
            state: self.stand.state(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::exports::quack::feedback::reads::{Kind, State, Stray};
    use crate::valid::tests::{draft, point};

    fn piece(first: u32, last: u32, title: &str) -> Piece {
        Piece {
            span: Span {
                path: "a.rs".into(),
                first,
                last,
            },
            title: title.into(),
        }
    }

    fn valid(overall: &str, points: &[(u32, u32, Kind, &str)]) -> Valid {
        let points = points
            .iter()
            .map(|&(first, last, kind, text)| point(first, last, kind, text))
            .collect();
        Valid::new(draft(overall, points), 100).unwrap()
    }

    /// A ledger with the fold read: 1 a concern, 2 a recommendation.
    fn read() -> Ledger {
        let mut ledger = Ledger::default();
        ledger.give(
            piece(1, 9, "the fold"),
            valid(
                "Sound, with one doubt.",
                &[
                    (2, 3, Kind::Concern, "It ignores errors."),
                    (5, 5, Kind::Recommendation, "Return a Result."),
                ],
            ),
        );
        ledger
    }

    fn states(ledger: &Ledger) -> Vec<(Number, State)> {
        ledger
            .accounts()
            .into_iter()
            .flat_map(|account| account.read.into_iter())
            .flat_map(|read| read.observations)
            .map(|o| (o.number, o.state))
            .collect()
    }

    #[test]
    fn a_shown_piece_has_no_read_until_one_is_given() {
        let mut ledger = Ledger::default();
        ledger.shown(piece(1, 9, "the fold"));
        assert_eq!(
            ledger.accounts(),
            [Account {
                piece: piece(1, 9, "the fold"),
                read: None
            }]
        );
    }

    #[test]
    fn a_piece_shown_again_is_one_account_with_its_last_title() {
        let mut ledger = Ledger::default();
        ledger.shown(piece(1, 9, "the fold"));
        ledger.shown(piece(10, 12, "the end"));
        ledger.shown(piece(1, 9, "the fold again"));
        let titles: Vec<String> = ledger
            .accounts()
            .into_iter()
            .map(|a| a.piece.title)
            .collect();
        assert_eq!(titles, ["the fold again", "the end"]);
    }

    #[test]
    fn a_read_reports_its_observations_numbered_from_one_on_the_pieces_file() {
        let mut ledger = read();
        let accounts = ledger.accounts();
        let read = accounts[0].read.as_ref().unwrap();
        assert_eq!(read.overall, "Sound, with one doubt.");
        assert_eq!(
            read.observations[1],
            contract::Observation {
                number: 2,
                site: Span {
                    path: "a.rs".into(),
                    first: 5,
                    last: 5
                },
                kind: Kind::Recommendation,
                text: "Return a Result.".into(),
                state: State::Standing,
            }
        );
        let next = ledger.give(
            piece(10, 12, "the end"),
            valid("Fine.", &[(11, 11, Kind::Nit, "A long line.")]),
        );
        assert_eq!(next.observations[0].number, 3);
    }

    #[test]
    fn a_read_of_a_piece_not_shown_makes_its_account() {
        let mut ledger = Ledger::default();
        ledger.give(piece(1, 9, "the fold"), valid("Fine.", &[]));
        assert_eq!(ledger.accounts().len(), 1);
    }

    #[test]
    fn giving_again_replaces_the_overall_and_drops_standing_observations() {
        let mut ledger = read();
        let given = ledger.give(
            piece(1, 9, "the fold"),
            valid("Sound.", &[(4, 4, Kind::Strength, "Clear names.")]),
        );
        assert_eq!(given.overall, "Sound.");
        let numbers: Vec<Number> = given.observations.iter().map(|o| o.number).collect();
        assert_eq!(numbers, [3]);
    }

    #[test]
    fn giving_again_keeps_an_observation_said_again_with_its_number_and_state() {
        let mut ledger = read();
        ledger.confirm(2).unwrap();
        let given = ledger.give(
            piece(1, 9, "the fold"),
            valid(
                "Sound.",
                &[
                    (5, 5, Kind::Recommendation, "Return a Result."),
                    (2, 3, Kind::Concern, "It ignores errors."),
                ],
            ),
        );
        let kept: Vec<(Number, State)> = given
            .observations
            .into_iter()
            .map(|o| (o.number, o.state))
            .collect();
        assert_eq!(kept, [(1, State::Standing), (2, State::Confirmed)]);
    }

    #[test]
    fn an_observation_said_again_on_other_lines_or_as_another_kind_is_new() {
        let mut ledger = read();
        let given = ledger.give(
            piece(1, 9, "the fold"),
            valid(
                "Sound.",
                &[
                    (2, 4, Kind::Concern, "It ignores errors."),
                    (5, 5, Kind::Nit, "Return a Result."),
                ],
            ),
        );
        let numbers: Vec<Number> = given.observations.iter().map(|o| o.number).collect();
        assert_eq!(numbers, [3, 4]);
    }

    #[test]
    fn giving_again_keeps_every_observation_the_owner_acted_on() {
        let mut ledger = read();
        ledger.dismiss(1, Text::new("we log them")).unwrap();
        ledger.confirm(2).unwrap();
        ledger.fulfil(2, 4).unwrap();
        let given = ledger.give(piece(1, 9, "the fold"), valid("Sound.", &[]));
        let kept: Vec<(Number, State)> = given
            .observations
            .into_iter()
            .map(|o| (o.number, o.state))
            .collect();
        assert_eq!(
            kept,
            [
                (1, State::Dismissed(Some("we log them".into()))),
                (2, State::Recorded(4))
            ]
        );
    }

    #[test]
    fn a_dropped_number_is_never_given_again() {
        let mut ledger = read();
        ledger.give(piece(1, 9, "the fold"), valid("Sound.", &[]));
        let given = ledger.give(
            piece(1, 9, "the fold"),
            valid("Sound.", &[(2, 3, Kind::Concern, "It ignores errors.")]),
        );
        assert_eq!(given.observations[0].number, 3);
    }

    #[test]
    fn confirm_dismiss_restore_and_fulfil_change_the_state() {
        let mut ledger = read();
        ledger.confirm(2).unwrap();
        assert_eq!(states(&ledger)[1], (2, State::Confirmed));
        ledger.dismiss(2, None).unwrap();
        assert_eq!(states(&ledger)[1], (2, State::Dismissed(None)));
        ledger.restore(2).unwrap();
        assert_eq!(states(&ledger)[1], (2, State::Standing));
        ledger.confirm(2).unwrap();
        assert_eq!(ledger.awaiting(2).map(|o| o.number), Ok(2));
        ledger.fulfil(2, 5).unwrap();
        assert_eq!(states(&ledger)[1], (2, State::Recorded(5)));
    }

    #[test]
    fn a_refused_change_carries_the_observation_as_it_stands_and_changes_nothing() {
        let mut ledger = read();
        let concern = || read().accounts()[0].read.clone().unwrap().observations[0].clone();
        assert_eq!(ledger.confirm(1), Err(Refusal::Unconfirmable(concern())));
        assert_eq!(ledger.restore(1), Err(Refusal::Unrestorable(concern())));
        assert_eq!(ledger.awaiting(1), Err(Refusal::Unconfirmed(concern())));
        assert_eq!(ledger.fulfil(1, 3), Err(Refusal::Unconfirmed(concern())));
        ledger.confirm(2).unwrap();
        ledger.fulfil(2, 3).unwrap();
        let recorded = ledger.accounts()[0].read.clone().unwrap().observations[1].clone();
        assert_eq!(
            ledger.dismiss(2, None),
            Err(Refusal::Undismissable(recorded))
        );
        assert_eq!(
            states(&ledger),
            [(1, State::Standing), (2, State::Recorded(3))]
        );
    }

    #[test]
    fn every_change_refuses_an_unknown_number() {
        let mut ledger = read();
        let unknown = Err(Refusal::Unknown(3));
        assert_eq!(ledger.confirm(3), unknown);
        assert_eq!(ledger.dismiss(3, None), unknown);
        assert_eq!(ledger.restore(3), unknown);
        assert_eq!(ledger.fulfil(3, 1), unknown);
        assert_eq!(ledger.awaiting(3), Err(Refusal::Unknown(3)));
    }

    #[test]
    fn a_stray_point_is_refused_before_the_ledger() {
        let raw = draft("Fine.", vec![point(1, 101, Kind::Nit, "a")]);
        assert_eq!(
            Valid::new(raw, 100),
            Err(Refusal::Stray(Stray {
                point: 0,
                lines: 100
            }))
        );
    }
}
