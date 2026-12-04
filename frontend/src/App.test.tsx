import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AppShell } from './App';
import FactList from './components/FactList';
import KnowledgeGraph from './components/KnowledgeGraph';
import SemanticSearch from './components/SemanticSearch';
import WorkspaceOverview from './components/WorkspaceOverview';

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(status === 204 ? null : JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

const sampleStats = {
  total_classes: 15,
  user_classes: 2,
  total_links: 19,
  user_links: 3,
  total_objects: 32,
  user_objects: 7,
  total_facts: 50,
  user_facts: 7,
  associations: 1,
  rules: 0,
};

const sampleWorkspaces = {
  knowledge_bases: [
    {
      id: 'family',
      name: 'Family Bidirectional VR (vr.htm)',
      description: 'Bidirectional virtual association Брат(X,Y).',
      preset: 'family',
      strict_v16: false,
      stats: sampleStats,
    },
    {
      id: 'banking',
      name: 'Banking Transient Events',
      description: 'Transient Transfer events with GE(V,0) invariant.',
      preset: 'banking',
      strict_v16: false,
      stats: { ...sampleStats, associations: 0, rules: 2 },
    },
  ],
  count: 2,
};

const sampleWorkspaceDetail = {
  ...sampleWorkspaces.knowledge_bases[0],
  classes: [
    {
      id: 20,
      name: 'Личность',
      categ: 'SET',
      parents: ['TOBJ'],
      genlk: null,
      is_nucleo: false,
    },
  ],
  links: [
    {
      id: 30,
      name: 'Родитель',
      ltype: 'REAL',
      arity: 2,
      aspects: [
        {
          id: 101,
          index: 0,
          name: 'Ребёнок',
          aspect_type: 'SET',
          form: '{&Личность}',
          domain: 'Личность',
          hold: false,
          is_ref: true,
          is_source: false,
          is_poly: false,
          is_local: false,
        },
        {
          id: 102,
          index: 1,
          name: 'Родитель',
          aspect_type: 'SET',
          form: '{&Личность}',
          domain: 'Личность',
          hold: false,
          is_ref: true,
          is_source: false,
          is_poly: false,
          is_local: false,
        },
      ],
      keys: [],
      is_nucleo: false,
    },
  ],
  associations: [{ link_id: 31, link_name: 'Брат', clause_count: 1 }],
  rules: [],
};

describe('Abrial Frontend UI', () => {
  const fetchMock = vi.fn<typeof fetch>();

  beforeEach(() => {
    fetchMock.mockReset();
    vi.stubGlobal('fetch', fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('loads health, workspaces, and switches active KB in AppShell', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url.endsWith('/api/v1/health')) {
        return jsonResponse({
          status: 'healthy',
          version: '0.1.0',
          engine: 'abrial-core',
          workspaces: 2,
          timestamp: 1700000000,
        });
      }
      if (url.endsWith('/api/v1/kb')) {
        return jsonResponse(sampleWorkspaces);
      }
      if (url.includes('/api/v1/kb/family')) {
        return jsonResponse(sampleWorkspaceDetail);
      }
      if (url.includes('/api/v1/kb/banking')) {
        return jsonResponse({
          ...sampleWorkspaces.knowledge_bases[1],
          classes: [],
          links: [],
          associations: [],
          rules: [{ id: 1, name: 'RuleTransfer', lhs_count: 3, alternatives_count: 1, is_nucleo: false }],
        });
      }
      return jsonResponse({ error: { code: 'NOT_FOUND', message: 'not mocked' } }, 404);
    });

    render(
      <MemoryRouter
        initialEntries={['/']}
        future={{ v7_startTransition: true, v7_relativeSplatPath: true }}
      >
        <AppShell />
      </MemoryRouter>,
    );

    expect(await screen.findByText(/API healthy · v0.1.0/)).toBeInTheDocument();
    expect(await screen.findByRole('heading', { name: 'Family Bidirectional VR (vr.htm)' })).toBeInTheDocument();

    const picker = screen.getByLabelText('Active workspace');
    fireEvent.change(picker, { target: { value: 'banking' } });

    expect(await screen.findByRole('heading', { name: 'Banking Transient Events' })).toBeInTheDocument();
  });

  it('loads DDL and exports canonical .AB in WorkspaceOverview', async () => {
    const mutated = vi.fn();
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.includes('/ddl') && init?.method === 'POST') {
        return jsonResponse({
          ok: true,
          load_report: {
            classes_loaded: 1,
            links_loaded: 1,
            objects_loaded: 2,
            facts_loaded: 1,
            associations_loaded: 0,
            rules_loaded: 0,
          },
          stats: sampleStats,
        });
      }
      if (url.includes('/export?format=json')) {
        return jsonResponse({ id: 'family', ddl: 'Личность:CLASS()\n' });
      }
      return jsonResponse(sampleWorkspaceDetail);
    });

    render(<WorkspaceOverview kbId="family" onWorkspaceMutated={mutated} />);

    expect(await screen.findByText('Личность')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('tab', { name: /n-ary Links/ }));
    expect((await screen.findAllByText('Родитель')).length).toBeGreaterThanOrEqual(2);
    expect(screen.getByText('Ребёнок')).toBeInTheDocument();

    const editor = screen.getByLabelText('Abrial DDL source');
    fireEvent.change(editor, { target: { value: 'City:CLASS()' } });
    fireEvent.click(screen.getByRole('button', { name: 'Apply DDL' }));

    expect(await screen.findByText(/DDL loaded atomically:/)).toBeInTheDocument();
    expect(mutated).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Generate .AB Export' }));
    expect(await screen.findByText(/Личность:CLASS\(\)/)).toBeInTheDocument();
  });

  it('renders VR provenance tree, 0-column truth badges, and 422 unbound retry in SemanticSearch', async () => {
    fetchMock.mockImplementation(async (_input, init) => {
      const body = JSON.parse(String(init?.body ?? '{}')) as {
        expr: string;
        open_scan: boolean;
      };
      if (body.expr === 'Брат(Анна, B)') {
        return jsonResponse({
          relation: 'Брат',
          columns: ['B'],
          rows: [
            {
              bindings: { B: 'Иван' },
              values: {},
              trace: {
                atom: 'Брат(Анна, Иван)',
                kind: 'VIRT',
                bindings: { X: 'Анна', Y: 'Иван', Z: 'Папа' },
                children: [
                  {
                    atom: 'Родитель(Анна, Папа)',
                    kind: 'REAL',
                    bindings: {},
                    children: [],
                  },
                  {
                    atom: 'NE(Анна, Иван)',
                    kind: 'PRIM',
                    bindings: {},
                    children: [],
                  },
                ],
              },
            },
          ],
        });
      }
      if (body.expr === 'Брат(Иван, Пётр)') {
        return jsonResponse({
          relation: 'Брат',
          columns: [],
          rows: [
            {
              bindings: {},
              values: {},
              trace: {
                atom: 'Брат(Иван, Пётр)',
                kind: 'VIRT',
                bindings: {},
                children: [],
              },
            },
          ],
        });
      }
      if (body.expr === 'Брат(X, Y)' && !body.open_scan) {
        return jsonResponse(
          {
            error: {
              code: 'UNBOUND_ASSOCIATION',
              message: 'Virtual association query requires at least one bound argument',
            },
          },
          422,
        );
      }
      return jsonResponse({
        relation: 'Брат',
        columns: ['X', 'Y'],
        rows: [{ bindings: { X: 'Анна', Y: 'Иван' }, values: {}, trace: null }],
      });
    });

    render(<SemanticSearch kbId="family" preset="family" />);

    fireEvent.click(screen.getByRole('button', { name: 'Run Query' }));

    expect(await screen.findByText('Иван')).toBeInTheDocument();
    expect(await screen.findByText('Родитель(Анна, Папа)')).toBeInTheDocument();
    expect(screen.getByText('NE(Анна, Иван)')).toBeInTheDocument();

    // 0-column ground truth check
    const input = screen.getByLabelText('Abrial query expression');
    fireEvent.change(input, { target: { value: 'Брат(Иван, Пётр)' } });
    fireEvent.click(screen.getByRole('button', { name: 'Run Query' }));
    expect(await screen.findByText('TRUE (ground match)')).toBeInTheDocument();

    // 422 UNBOUND_ASSOCIATION + retry with allow open scan
    fireEvent.change(input, { target: { value: 'Брат(X, Y)' } });
    fireEvent.click(screen.getByRole('button', { name: 'Run Query' }));
    expect(await screen.findByText(/UNBOUND_ASSOCIATION/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Retry with Allow open scan' }));
    await waitFor(() => {
      expect(screen.getByText('Анна')).toBeInTheDocument();
    });
  });

  it('displays committed event trace and 409 rollback backtracking trace in FactList', async () => {
    const mutated = vi.fn();
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.includes('/events') && init?.method === 'POST') {
        const body = JSON.parse(String(init.body ?? '{}')) as { expr: string };
        if (body.expr.includes('999')) {
          return jsonResponse(
            {
              error: {
                code: 'TRANSACTION_ROLLBACK',
                message: 'RuleNonNeg failed: GE(-899, 0) is false',
                trace: [
                  'assert_event Transfer(Alice, Bob, 999)',
                  'fire RuleTransfer -> Balance(Alice, -899)',
                  'fire RuleNonNeg -> FAIL, rolling back undo log',
                ],
              },
            },
            409,
          );
        }
        return jsonResponse({
          ok: true,
          tx: {
            root_fact: null,
            committed: true,
            steps: 3,
            trace: [
              'assert_event Transfer(Alice, Bob, 30)',
              'fire RuleTransfer -> Balance(Alice, 70), Balance(Bob, 80)',
              'retract transient event Transfer',
            ],
          },
          stats: sampleStats,
        });
      }
      if (url.includes('/facts?')) {
        return jsonResponse({
          facts: [
            {
              id: 42,
              link_id: 30,
              relation: 'Balance',
              arity: 2,
              args: [
                { aspect: 'Acc', object_id: 50, display: 'Alice', class_name: 'Account' },
                { aspect: 'Amount', object_id: 51, display: '100', class_name: 'INT' },
              ],
              is_nucleo: false,
              is_event: false,
            },
          ],
          count: 1,
          total: 1,
          offset: 0,
          limit: 50,
        });
      }
      return jsonResponse(sampleWorkspaceDetail);
    });

    render(<FactList kbId="banking" preset="banking" onWorkspaceMutated={mutated} />);

    expect(await screen.findByText('Alice')).toBeInTheDocument();

    // Commit transient event
    fireEvent.click(screen.getByRole('button', { name: 'Fire Event' }));
    expect(await screen.findByText('COMMITTED')).toBeInTheDocument();
    expect(screen.getByText(/retract transient event Transfer/)).toBeInTheDocument();
    expect(mutated).toHaveBeenCalledTimes(1);

    // Trigger 409 TRANSACTION_ROLLBACK
    fireEvent.click(screen.getByRole('button', { name: /Overdraft Rollback/ }));
    expect(await screen.findByText('TRANSACTION ROLLBACK (409)')).toBeInTheDocument();
    expect(screen.getByText(/RuleNonNeg failed: GE\(-899, 0\) is false/)).toBeInTheDocument();
    expect(screen.getByText(/rolling back undo log/)).toBeInTheDocument();
  });

  it('renders n-ary hyperedge diamonds and inspects object aspects in KnowledgeGraph', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes('/graph?')) {
        return jsonResponse({
          mode: 'data',
          truncated: false,
          nodes: [
            {
              id: 'obj:50',
              object_id: 50,
              kind: 'entity',
              label: 'Acme',
              class_name: 'Supplier',
              categ: null,
              is_nucleo: false,
            },
            {
              id: 'fact:99',
              object_id: null,
              kind: 'hyperedge',
              label: 'Supply',
              class_name: 'LINK',
              categ: null,
              is_nucleo: false,
            },
          ],
          edges: [
            {
              id: 'e:99:0',
              source: 'fact:99',
              target: 'obj:50',
              relation: 'Supply',
              aspect_name: 'S',
              aspect_form: '{&Supplier}',
              fact_id: 99,
            },
          ],
        });
      }
      if (url.includes('/nav/50')) {
        return jsonResponse({
          object_id: 50,
          display: 'Acme',
          class_name: 'Supplier',
          is_nucleo: false,
          aspects: [
            {
              summary: {
                link_id: 30,
                link_name: 'Supply',
                aspect_idx: 0,
                aspect_name: 'S',
                aspect_type: 'SET',
                count: 1,
              },
              facts: [
                {
                  id: 99,
                  link_id: 30,
                  relation: 'Supply',
                  arity: 3,
                  args: [
                    { aspect: 'S', object_id: 50, display: 'Acme', class_name: 'Supplier' },
                  ],
                  is_nucleo: false,
                  is_event: false,
                },
              ],
            },
          ],
        });
      }
      return jsonResponse({ error: { code: 'NOT_FOUND', message: 'not mocked' } }, 404);
    });

    const { container } = render(<KnowledgeGraph kbId="supply" />);

    expect(await screen.findByText(/2 nodes · 1 edges/)).toBeInTheDocument();
    await waitFor(() => {
      expect(container.querySelector('polygon')).not.toBeNull();
      expect(container.querySelector('circle')).not.toBeNull();
    });

    const entityGroup = container.querySelector('circle')?.parentElement;
    expect(entityGroup).not.toBeNull();
    if (entityGroup) {
      fireEvent.click(entityGroup);
    }

    expect(await screen.findByText('Supply.S')).toBeInTheDocument();
    expect(screen.getByText(/OID #50/)).toBeInTheDocument();
  });
});
