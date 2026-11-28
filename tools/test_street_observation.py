"""Check which observations can qualify the real street course."""
import unittest

if __package__:
    from .street_observation import assess_observation
else:
    from street_observation import assess_observation


class StreetObservationTests(unittest.TestCase):
    def test_observer_verdict_on_the_intended_display(self):
        for hz in (119, 120, 143, 144):
            display = {"device": "display A", "refresh_hz": hz}
            for answer, expected in (("smooth", "passed"), ("judder", "failed"),
                                     ("unsure", "inconclusive"), ("unobserved", "inconclusive")):
                with self.subTest(hz=hz, answer=answer):
                    self.assertEqual(assess_observation(0, True, [display] * 2, False, answer)[0], expected)

    def test_favorable_answer_cannot_override_missing_route_or_display_evidence(self):
        screen = {"device": "display A", "refresh_hz": 120}
        other = dict(screen, device="display B")
        for rc, complete, displays, remote in (
            (1, True, [screen], False), (0, False, [screen], False), (0, True, [screen], True),
            (0, True, [], False), (0, True, [screen, None], False), (0, True, [screen, other], False),
            (0, True, [dict(screen, refresh_hz=60)], False),
        ):
            with self.subTest(rc=rc, complete=complete, displays=displays, remote=remote):
                verdict, reason = assess_observation(rc, complete, displays, remote, "smooth")
                self.assertEqual(verdict, "inconclusive")
                self.assertTrue(reason)
