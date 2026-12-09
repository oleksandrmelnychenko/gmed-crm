import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";

import { useActionLock, useKeyedActionLock } from "./use-action-lock";

describe("useActionLock", () => {
  it("exports both single and keyed action lock hooks", () => {
    expect(typeof useActionLock).toBe("function");
    expect(typeof useKeyedActionLock).toBe("function");
  });

  it("initializes unlocked during SSR render", () => {
    const spy = vi.fn();
    function Probe() {
      const { busy } = useActionLock();
      const keyed = useKeyedActionLock<string>();
      spy(busy, keyed.isBusy("row-1"));
      return null;
    }
    renderToStaticMarkup(<Probe />);
    expect(spy).toHaveBeenCalledWith(false, false);
  });
});
