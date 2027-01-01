import json, sys, xml.etree.ElementTree as ET, subprocess
codes='AF AL DZ AD AO AG AR AM AU AT AZ BS BH BD BB BY BE BZ BJ BT BO BA BW BR BN BG BF BI CV KH CM CA CF TD CL CN CO KM CG CD CR CI HR CU CY CZ DK DJ DM DO EC EG SV GQ ER EE SZ ET FJ FI FR GA GM GE DE GH GR GD GT GN GW GY HT HN HU IS IN ID IR IQ IE IL IT JM JP JO KZ KE KI KP KR KW KG LA LV LB LS LR LY LI LT LU MG MW MY MV ML MT MH MR MU MX FM MD MC MN ME MA MZ MM NA NR NP NL NZ NI NE NG MK NO OM PK PW PA PG PY PE PH PL PT QA RO RU RW KN LC VC WS SM ST SA SN RS SC SL SG SK SI SB SO ZA SS ES LK SD SR SE CH SY TJ TZ TH TL TG TO TT TN TR TM TV UG UA AE GB US UY UZ VU VE VN YE ZM ZW VA PS'.split()
assert len(set(codes))==195
cldr, iso, date = sys.argv[1:]
root=ET.parse(cldr).getroot()
mapping= {}
primary = {}
for region in root.findall('./currencyData/region'):
 if region.get('iso3166') not in codes: continue
 for c in region.findall('currency'):
  if c.get('tender')!='false' and c.get('from','')<=date<=c.get('to','9999'):
   mapping.setdefault(region.get('iso3166'),set()).add(c.get('iso4217'))
   primary.setdefault(region.get('iso3166'), c.get('iso4217'))
assert set(codes) == mapping.keys(), set(codes) - mapping.keys()
mapping['PS'].update({'ILS','JOD'})
currencies=sorted(set.union(*mapping.values(), {'SVC'}))
precision = {row.findtext('Ccy'): row.findtext('CcyMnrUnts')
             for row in ET.parse(iso).findall('.//CcyNtry')}
assert set(currencies) <= precision.keys()
js="""const codes=JSON.parse(process.argv[1]); for(const code of codes){ const name=l=>new Intl.DisplayNames([l],{type:'currency'}).of(code);const symbol=new Intl.NumberFormat('en',{style:'currency',currency:code,currencyDisplay:'narrowSymbol'}).formatToParts(1).find(x=>x.type==='currency').value;console.log([code,name('en'),name('es'),symbol].join('\\t'));}"""
out=subprocess.check_output(['node','-e',js,json.dumps(currencies)],text=True)
open('crates/ob-app/src/currencies.tsv','w').write(''.join(
    f'{line}\t{precision[line.split(chr(9))[0]]}\n' for line in out.splitlines()))
print(len(currencies))
open('crates/ob-app/src/currency_regions.tsv','w').write(''.join(f'{r}\t{"ILS" if r == "PS" else primary[r]}\n' for r in sorted(mapping)))
