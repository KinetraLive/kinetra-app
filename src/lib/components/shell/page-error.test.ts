import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import PageError from "./PageError.svelte";
import AppError from "../../../routes/(app)/+error.svelte";
import RootError from "../../../routes/+error.svelte";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("says the page failed, that graphics on air keep running, and reloads the page", async () => {
  const reload = vi.fn();
  vi.stubGlobal("location", { ...location, reload });
  render(PageError);
  expect(screen.getByRole("alert")).toBeTruthy();
  expect(screen.getByRole("heading", { name: "This page ran into a problem" })).toBeTruthy();
  expect(screen.getByText("Graphics on air keep running.")).toBeTruthy();
  await fireEvent.click(screen.getByRole("button", { name: "Reload page" }));
  expect(reload).toHaveBeenCalledOnce();
});

it("is what both error routes show (not SvelteKit's bare status page)", () => {
  for (const Route of [AppError, RootError]) {
    render(Route);
    expect(screen.getByRole("heading", { name: "This page ran into a problem" })).toBeTruthy();
    cleanup();
  }
});
