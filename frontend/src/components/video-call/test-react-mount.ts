import type * as ReactNamespace from "react";

type ReactModule = typeof ReactNamespace;
type AnyProps = Record<string, unknown>;
type ComponentFn = (props: AnyProps) => unknown;

interface StateHook {
  kind: "state";
  value: unknown;
  set: (next: unknown) => void;
}
interface RefHook {
  kind: "ref";
  ref: { current: unknown };
}
interface EffectHook {
  kind: "effect";
  deps: readonly unknown[] | undefined;
  pending: (() => void | (() => void)) | null;
  cleanup: (() => void) | null;
}
interface MemoHook {
  kind: "memo";
  deps: readonly unknown[] | undefined;
  value: unknown;
}
interface IdHook {
  kind: "id";
  value: string;
}
type Hook = StateHook | RefHook | EffectHook | MemoHook | IdHook;

export interface MountedElement {
  type: string;
  props: AnyProps;
  children: MountedChild[];
}
export type MountedChild = MountedElement | string;

interface Fiber {
  id: number;
  type: unknown;
  key: string | number | null;
  hooks: Hook[];
  children: Fiber[];
  output: MountedChild[];
  mounted: boolean;
}

interface LazyRecord {
  status: "idle" | "pending" | "resolved" | "rejected";
  component: ComponentFn | null;
  loader: () => Promise<{ default: ComponentFn }>;
  waiters: Set<() => void>;
}

const LAZY_SYMBOL = Symbol("test-react-mount.lazy");
const FORWARD_REF_TYPE = Symbol.for("react.forward_ref");
const MEMO_TYPE = Symbol.for("react.memo");
const PROVIDER_TYPE = Symbol.for("react.provider");
const CONTEXT_TYPE = Symbol.for("react.context");

interface HarnessState {
  rootElement: ReactNamespace.ReactElement;
  rootFiber: Fiber | null;
  currentFiber: Fiber | null;
  hookIndex: number;
  rendering: boolean;
  needsRender: boolean;
  unmounted: boolean;
  nextFiberId: number;
  contextValues: Map<unknown, unknown[]>;
  rerenderRoot: () => void;
}

let activeHarness: HarnessState | null = null;

function depsChanged(prev: readonly unknown[] | undefined, next: readonly unknown[] | undefined): boolean {
  if (prev === undefined || next === undefined) return true;
  if (prev.length !== next.length) return true;
  for (let i = 0; i < prev.length; i += 1) {
    if (!Object.is(prev[i], next[i])) return true;
  }
  return false;
}

function isElement(value: unknown): value is { type: unknown; key: string | number | null; props: AnyProps } {
  return typeof value === "object" && value !== null && "$$typeof" in value && "type" in value && "props" in value;
}

function isLazyComponent(type: unknown): type is { [LAZY_SYMBOL]: LazyRecord } {
  return typeof type === "object" && type !== null && LAZY_SYMBOL in type;
}

function unwrapCallable(type: unknown): ComponentFn | null {
  if (typeof type === "function") return type as ComponentFn;
  if (typeof type === "object" && type !== null) {
    const obj = type as { $$typeof?: symbol; render?: ComponentFn; type?: unknown };
    if (obj.$$typeof === FORWARD_REF_TYPE && typeof obj.render === "function") {
      return (props) => obj.render!(props);
    }
    if (obj.$$typeof === MEMO_TYPE) return unwrapCallable(obj.type);
  }
  return null;
}

function isContextProvider(type: unknown): { context: unknown } | null {
  if (typeof type !== "object" || type === null) return null;
  const obj = type as { $$typeof?: symbol; _context?: unknown };
  if (obj.$$typeof === PROVIDER_TYPE) return { context: obj._context };
  if (obj.$$typeof === CONTEXT_TYPE) return { context: obj };
  return null;
}

function unmountFiber(fiber: Fiber) {
  fiber.mounted = false;
  for (const child of fiber.children) unmountFiber(child);
  for (const hook of fiber.hooks) {
    if (hook.kind === "effect" && hook.cleanup) {
      const fn = hook.cleanup;
      hook.cleanup = null;
      fn();
    }
  }
}

function collectPendingEffects(fiber: Fiber, list: EffectHook[]) {
  for (const child of fiber.children) collectPendingEffects(child, list);
  for (const hook of fiber.hooks) {
    if (hook.kind === "effect" && hook.pending) list.push(hook);
  }
}

function normalizeChildren(node: unknown): unknown[] {
  if (node === null || node === undefined || typeof node === "boolean") return [];
  if (Array.isArray(node)) return node.flatMap(normalizeChildren);
  return [node];
}

function reconcileList(harness: HarnessState, prevChildren: Fiber[], items: unknown[]): { fibers: Fiber[]; output: MountedChild[] } {
  const nextFibers: Fiber[] = [];
  const output: MountedChild[] = [];
  const used = new Set<number>();

  items.forEach((item, index) => {
    if (typeof item === "string" || typeof item === "number") {
      output.push(String(item));
      return;
    }
    if (!isElement(item)) return;

    const matchKey = item.key ?? index;
    let prevIndex = -1;
    for (let i = 0; i < prevChildren.length; i += 1) {
      if (used.has(i)) continue;
      if (prevChildren[i]?.type === item.type && prevChildren[i]?.key === matchKey) {
        prevIndex = i;
        break;
      }
    }
    const existing = prevIndex >= 0 ? prevChildren[prevIndex]! : null;
    if (prevIndex >= 0) used.add(prevIndex);

    const fiber: Fiber = existing ?? {
      id: ++harness.nextFiberId,
      type: item.type,
      key: matchKey,
      hooks: [],
      children: [],
      output: [],
      mounted: true,
    };

    const provider = isContextProvider(item.type);
    if (provider) {
      const stack = harness.contextValues.get(provider.context) ?? [];
      stack.push(item.props.value);
      harness.contextValues.set(provider.context, stack);
      const sub = reconcileList(harness, fiber.children, normalizeChildren(item.props.children));
      stack.pop();
      fiber.children = sub.fibers;
      fiber.output = sub.output;
      nextFibers.push(fiber);
      output.push(...sub.output);
      return;
    }

    if (isLazyComponent(item.type)) {
      const record = item.type[LAZY_SYMBOL];
      if (record.status === "idle") {
        record.status = "pending";
        void record.loader().then(
          (mod) => {
            record.component = mod.default;
            record.status = "resolved";
            for (const wake of [...record.waiters]) wake();
            record.waiters.clear();
          },
          () => {
            record.status = "rejected";
            record.waiters.clear();
          },
        );
      }
      if (record.status === "resolved" && record.component) {
        const prevFiber = harness.currentFiber;
        const prevIndexHook = harness.hookIndex;
        harness.currentFiber = fiber;
        harness.hookIndex = 0;
        const rendered = record.component(item.props);
        harness.currentFiber = prevFiber;
        harness.hookIndex = prevIndexHook;
        const sub = reconcileList(harness, fiber.children, normalizeChildren(rendered));
        fiber.children = sub.fibers;
        fiber.output = sub.output;
        nextFibers.push(fiber);
        output.push(...sub.output);
      } else {
        record.waiters.add(() => {
          if (!harness.unmounted) harness.rerenderRoot();
        });
        for (const child of fiber.children) unmountFiber(child);
        fiber.children = [];
        fiber.output = [];
        nextFibers.push(fiber);
      }
      return;
    }

    if (typeof item.type === "string") {
      const sub = reconcileList(harness, fiber.children, normalizeChildren(item.props.children));
      fiber.children = sub.fibers;
      const host: MountedElement = { type: item.type, props: item.props, children: sub.output };
      fiber.output = [host];
      nextFibers.push(fiber);
      output.push(host);
      return;
    }

    const fn = unwrapCallable(item.type);
    if (fn) {
      const prevFiber = harness.currentFiber;
      const prevIndexHook = harness.hookIndex;
      harness.currentFiber = fiber;
      harness.hookIndex = 0;
      const rendered = fn(item.props);
      harness.currentFiber = prevFiber;
      harness.hookIndex = prevIndexHook;
      const sub = reconcileList(harness, fiber.children, normalizeChildren(rendered));
      fiber.children = sub.fibers;
      fiber.output = sub.output;
      nextFibers.push(fiber);
      output.push(...sub.output);
      return;
    }

    const sub = reconcileList(harness, fiber.children, normalizeChildren(item.props.children));
    fiber.children = sub.fibers;
    fiber.output = sub.output;
    nextFibers.push(fiber);
    output.push(...sub.output);
  });

  prevChildren.forEach((child, index) => {
    if (!used.has(index)) unmountFiber(child);
  });

  return { fibers: nextFibers, output };
}

function flushRender(harness: HarnessState) {
  if (harness.unmounted) return;
  if (harness.rendering) {
    harness.needsRender = true;
    return;
  }
  const previousActive = activeHarness;
  activeHarness = harness;
  try {
    let passes = 0;
    do {
      harness.needsRender = false;
      harness.rendering = true;
      const prevList = harness.rootFiber ? [harness.rootFiber] : [];
      const res = reconcileList(harness, prevList, [harness.rootElement]);
      harness.rootFiber = res.fibers[0] ?? null;
      harness.rendering = false;

      const effects: EffectHook[] = [];
      if (harness.rootFiber) collectPendingEffects(harness.rootFiber, effects);
      for (const hook of effects) {
        const create = hook.pending;
        hook.pending = null;
        if (hook.cleanup) {
          const oldCleanup = hook.cleanup;
          hook.cleanup = null;
          oldCleanup();
        }
        if (create) {
          const nextCleanup = create();
          hook.cleanup = typeof nextCleanup === "function" ? nextCleanup : null;
        }
      }
      passes += 1;
      if (passes > 25) throw new Error("Too many re-renders in test-react-mount");
    } while (harness.needsRender && !harness.unmounted);
  } finally {
    harness.rendering = false;
    activeHarness = previousActive;
  }
}

/**
 * Wraps React hooks for `vi.mock("react", ...)`: outside `mountElement()` every
 * hook delegates directly to real React so `renderToStaticMarkup` keeps working.
 */
export function wrapReactHooks(actual: ReactModule): ReactModule {
  const hookState = ((initial: unknown) => {
    const harness = activeHarness;
    if (!harness || !harness.currentFiber) return actual.useState(initial);
    const fiber = harness.currentFiber;
    const idx = harness.hookIndex++;
    const existing = fiber.hooks[idx];
    if (existing && existing.kind === "state") return [existing.value, existing.set];
    const value = typeof initial === "function" ? (initial as () => unknown)() : initial;
    const slot: StateHook = {
      kind: "state",
      value,
      set(next: unknown) {
        if (!fiber.mounted || harness.unmounted) return;
        const resolved = typeof next === "function" ? (next as (prev: unknown) => unknown)(slot.value) : next;
        if (Object.is(resolved, slot.value)) return;
        slot.value = resolved;
        harness.rerenderRoot();
      },
    };
    fiber.hooks[idx] = slot;
    return [slot.value, slot.set];
  }) as ReactModule["useState"];

  const hookRef = ((initial: unknown) => {
    const harness = activeHarness;
    if (!harness || !harness.currentFiber) return actual.useRef(initial);
    const fiber = harness.currentFiber;
    const idx = harness.hookIndex++;
    const existing = fiber.hooks[idx];
    if (existing && existing.kind === "ref") return existing.ref;
    const slot: RefHook = { kind: "ref", ref: { current: initial } };
    fiber.hooks[idx] = slot;
    return slot.ref;
  }) as ReactModule["useRef"];

  const hookEffect = ((create: () => void | (() => void), deps?: readonly unknown[]) => {
    const harness = activeHarness;
    if (!harness || !harness.currentFiber) return actual.useEffect(create, deps);
    const fiber = harness.currentFiber;
    const idx = harness.hookIndex++;
    const existing = fiber.hooks[idx];
    if (existing && existing.kind === "effect") {
      if (depsChanged(existing.deps, deps)) {
        existing.deps = deps;
        existing.pending = create;
      }
      return;
    }
    fiber.hooks[idx] = { kind: "effect", deps, pending: create, cleanup: null };
  }) as ReactModule["useEffect"];

  const hookMemo = ((factory: () => unknown, deps: readonly unknown[]) => {
    const harness = activeHarness;
    if (!harness || !harness.currentFiber) return actual.useMemo(factory, deps);
    const fiber = harness.currentFiber;
    const idx = harness.hookIndex++;
    const existing = fiber.hooks[idx];
    if (existing && existing.kind === "memo" && !depsChanged(existing.deps, deps)) return existing.value;
    const value = factory();
    fiber.hooks[idx] = { kind: "memo", deps, value };
    return value;
  }) as ReactModule["useMemo"];

  const hookCallback = ((fn: unknown, deps: readonly unknown[]) => {
    const harness = activeHarness;
    if (!harness || !harness.currentFiber) return actual.useCallback(fn as never, deps);
    return hookMemo(() => fn, deps);
  }) as ReactModule["useCallback"];

  const hookId = (() => {
    const harness = activeHarness;
    if (!harness || !harness.currentFiber) return actual.useId();
    const fiber = harness.currentFiber;
    const idx = harness.hookIndex++;
    const existing = fiber.hooks[idx];
    if (existing && existing.kind === "id") return existing.value;
    const value = `:r${fiber.id}-${idx}:`;
    fiber.hooks[idx] = { kind: "id", value };
    return value;
  }) as ReactModule["useId"];

  const hookContext = ((context: ReactNamespace.Context<unknown>) => {
    const harness = activeHarness;
    if (!harness || !harness.currentFiber) return actual.useContext(context);
    const stack = harness.contextValues.get(context);
    if (stack && stack.length > 0) return stack[stack.length - 1];
    return (context as unknown as { _currentValue?: unknown })._currentValue;
  }) as ReactModule["useContext"];

  const hookUse = ((usable: unknown) => {
    const harness = activeHarness;
    if (!harness || !harness.currentFiber) return actual.use(usable as never);
    return hookContext(usable as ReactNamespace.Context<unknown>);
  }) as ReactModule["use"];

  const hookSyncExternalStore = ((
    subscribe: (onStoreChange: () => void) => () => void,
    getSnapshot: () => unknown,
    getServerSnapshot?: () => unknown,
  ) => {
    const harness = activeHarness;
    if (!harness || !harness.currentFiber) {
      return actual.useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot);
    }
    const value = getSnapshot();
    hookEffect(() => subscribe(() => harness.rerenderRoot()), [subscribe]);
    return value;
  }) as ReactModule["useSyncExternalStore"];

  const lazyWrap = ((loader: () => Promise<{ default: ComponentFn }>) => {
    const realLazy = actual.lazy(loader as never);
    const record: LazyRecord = { status: "idle", component: null, loader, waiters: new Set() };
    Object.defineProperty(realLazy, LAZY_SYMBOL, { value: record });
    return realLazy;
  }) as unknown as ReactModule["lazy"];

  const SuspenseWrap = ((props: { children?: ReactNamespace.ReactNode; fallback?: ReactNamespace.ReactNode }) => {
    if (!activeHarness) return actual.createElement(actual.Suspense, props);
    return props.children ?? null;
  }) as unknown as ReactModule["Suspense"];

  return {
    ...actual,
    useState: hookState,
    useRef: hookRef,
    useEffect: hookEffect,
    useLayoutEffect: hookEffect,
    useMemo: hookMemo,
    useCallback: hookCallback,
    useId: hookId,
    useContext: hookContext,
    use: hookUse,
    useSyncExternalStore: hookSyncExternalStore,
    lazy: lazyWrap,
    Suspense: SuspenseWrap,
  };
}

export function textOf(node: MountedChild | MountedChild[]): string {
  if (Array.isArray(node)) return node.map(textOf).join("");
  if (typeof node === "string") return node;
  return node.children.map(textOf).join("");
}

function walk(children: MountedChild[], predicate: (el: MountedElement) => boolean, out: MountedElement[]) {
  for (const child of children) {
    if (typeof child === "string") continue;
    if (predicate(child)) out.push(child);
    walk(child.children, predicate, out);
  }
}

export interface MountedRoot {
  output(): MountedChild[];
  findAll(predicate: (el: MountedElement) => boolean): MountedElement[];
  find(predicate: (el: MountedElement) => boolean): MountedElement | undefined;
  text(): string;
  rerender(next: ReactNamespace.ReactElement): void;
  unmount(): void;
}

export function mountElement(element: ReactNamespace.ReactElement): MountedRoot {
  const harness: HarnessState = {
    rootElement: element,
    rootFiber: null,
    currentFiber: null,
    hookIndex: 0,
    rendering: false,
    needsRender: false,
    unmounted: false,
    nextFiberId: 0,
    contextValues: new Map(),
    rerenderRoot: () => flushRender(harness),
  };
  flushRender(harness);

  return {
    output: () => harness.rootFiber?.output ?? [],
    findAll(predicate) {
      const out: MountedElement[] = [];
      walk(harness.rootFiber?.output ?? [], predicate, out);
      return out;
    },
    find(predicate) {
      const out: MountedElement[] = [];
      walk(harness.rootFiber?.output ?? [], predicate, out);
      return out[0];
    },
    text: () => textOf(harness.rootFiber?.output ?? []),
    rerender(next) {
      if (harness.unmounted) return;
      harness.rootElement = next;
      flushRender(harness);
    },
    unmount() {
      if (harness.unmounted) return;
      harness.unmounted = true;
      if (harness.rootFiber) unmountFiber(harness.rootFiber);
      harness.rootFiber = null;
    },
  };
}
