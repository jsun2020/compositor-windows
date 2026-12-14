import { describe, expect, it } from "vitest";
import { hiddenClippingStack } from "../../src/actions/layers";

const layer = (id: string, o: Partial<{ visible: boolean; parentId: string | null; maskSourceId: string | null }> = {}) =>
  ({ id, visible: true, parentId: null as string | null, maskSourceId: null as string | null, ...o });

describe("a clipped layer's eye", () => {
  it("with its base hidden shows the base and every layer clipped to it", () => {
    const layers = [layer("base", { visible: false }), layer("a", { maskSourceId: "base" }), layer("b", { maskSourceId: "base", visible: false }), layer("other")];
    expect(hiddenClippingStack(layers, "a")).toEqual(["base", "a", "b"]);
    expect(hiddenClippingStack(layers, "b")).toEqual(["base", "a", "b"]);
  });
  it("is an ordinary eye when the base shows, the layer is not clipped, or the base is in another folder", () => {
    expect(hiddenClippingStack([layer("base"), layer("a", { maskSourceId: "base" })], "a")).toBeNull();
    expect(hiddenClippingStack([layer("a", { visible: false })], "a")).toBeNull();
    expect(hiddenClippingStack([layer("base", { visible: false, parentId: "f" }), layer("a", { maskSourceId: "base" })], "a")).toBeNull();
  });
});
