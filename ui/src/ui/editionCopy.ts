import type { ThemeDef } from './theme';

// Every edition carries the same printed caption structure. The words identify
// the actual pictured material and its palette; no invented pressing numbers,
// ambiguous A/B modes, or vague taglines that could be mistaken for controls.
export const EDITION_COPY: Record<ThemeDef['id'],{title:string;detail:string}> = {
  dark:{title:'vinyl sleeve',detail:'black / electric pink'},
  light:{title:'test pressing',detail:'silver / slate blue'},
  burnt:{title:'charred paper',detail:'amber / espresso'},
  candy:{title:'candy wrappers',detail:'pink / lavender'},
  press:{title:'newsprint',detail:'parchment / sage'},
  afterdark:{title:'city after dark',detail:'indigo / lilac'},
  lime:{title:'citrus collage',detail:'lime / forest black'},
  cobalt:{title:'studio schematic',detail:'navy / ice blue'},
  cherry:{title:'cherry lacquer',detail:'crimson / coral'},
  gold:{title:'gold record',detail:'brass / ivory'},
};

// Visible color descriptions, not taglines. Swatches are rendered from the actual theme tokens.
export const EDITION_COLORS: Record<ThemeDef['id'],{title:string;detail:string}> = {
  dark:{title:'coal black',detail:'black vinyl / electric pink'},
  light:{title:'paper white',detail:'silver grey / slate blue'},
  burnt:{title:'burnt orange',detail:'espresso / warm cream'},
  candy:{title:'candy pink',detail:'cream / periwinkle'},
  press:{title:'newsprint ivory',detail:'terracotta / sage'},
  afterdark:{title:'midnight violet',detail:'deep indigo / periwinkle'},
  lime:{title:'acid lime',detail:'forest black / chartreuse'},
  cobalt:{title:'cobalt blue',detail:'navy / ice blue'},
  cherry:{title:'cherry red',detail:'blood red / vermilion'},
  gold:{title:'warm gold',detail:'ivory / antique brass'},
};
