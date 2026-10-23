"""Implement the block ownership exercise; do not edit the acceptance cases."""


def check_ownership(start, count, allocated, claims):
    # allocated: set of absolute block IDs marked allocated in the bitmap.
    # claims: list of absolute block IDs referenced by data/index pointers.
    # Inputs are trusted integers; allocated is a subset of the region.
    # Return sorted, unique block IDs per category without mutating inputs.
    return {"range": [], "free_reference": [], "duplicate": [], "unowned": []}
