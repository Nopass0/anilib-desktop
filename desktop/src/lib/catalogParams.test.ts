import { describe, expect, it } from "vitest";
import { activeFilterCount, cycleTriState, filterFromParams, filterToParams, toggleId } from "./catalogParams";
import type { CatalogFilter } from "./types";

describe("catalog URL params", () => {
  it("round-trips a filter", () => {
    const f: CatalogFilter = { q: "маг", sortBy: "rate_avg", sortType: "asc", genres: [1, 2], genresExclude: [3], types: [16], yearMin: 2020, ratingMin: 7.5 };
    expect(filterFromParams(filterToParams(f))).toEqual(f);
  });

  it("ignores invalid values", () => {
    const f = filterFromParams(new URLSearchParams("sort=hack&dir=up&genres=1,x,3&yearMin=abc&q=%20%20"));
    expect(f).toEqual({ genres: [1, 3] });
  });

  it("omits empty values when serialising", () => {
    expect(filterToParams({ q: "  ", genres: [] }).toString()).toBe("");
  });
});

describe("filter editing", () => {
  it("cycles include → exclude → none", () => {
    let f: CatalogFilter = {};
    f = cycleTriState(f, 7, "genres");
    expect(f.genres).toEqual([7]);
    f = cycleTriState(f, 7, "genres");
    expect(f.genres).toEqual([]);
    expect(f.genresExclude).toEqual([7]);
    f = cycleTriState(f, 7, "genres");
    expect(f.genresExclude).toEqual([]);
  });

  it("toggles ids and counts active criteria", () => {
    let f = toggleId({}, "types", 16);
    f = toggleId(f, "status", 1);
    expect(activeFilterCount({ ...f, yearMin: 2000 })).toBe(3);
    expect(toggleId(f, "types", 16).types).toEqual([]);
  });
});
