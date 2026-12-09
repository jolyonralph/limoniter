Names for Limoniter's name maker. Both sources are works of the United States government and in the public domain.

surnames.bin  The 5,000 most common surnames of the 2010 Census, with how many people have each.
              US Census Bureau, "Frequently Occurring Surnames from the 2010 Census"
              https://www.census.gov/topics/population/genealogy/data/2010_surnames.html
              file: https://www2.census.gov/topics/genealogy/2010surnames/names.zip (Names_2010Census.csv)

first.bin     First names by decade of birth and sex, 1880s to 2010s (the 2010s to 2017), the 300 most given for
              each decade and sex: the Social Security Administration's national baby names
              (https://www.ssa.gov/oact/babynames/limits.html). The SSA's site refuses automated downloads
              (HTTP 403), so the same figures were taken from the R package babynames 1.0.1 by Hadley Wickham
              (https://cran.r-project.org/package=babynames, data/babynames.rda, licence CC0), which holds the
              SSA's data for 1880-2017 unchanged, written out as the SSA's yobYYYY.txt files and given to
              tools/gen_names.py as its third argument.

Built by tools/gen_names.py. Nothing is invented: every name in the packed files is in the source.

first-gb.bin  England and Wales: the top 100 boys' and girls' names (the top 50 for 2019 and 2020) of 2019 to 2025, Office for
              National Statistics (https://www.ons.gov.uk/peoplepopulationandcommunity/birthsdeathsandmarriages/livebirths/
              datasets/babynamesenglandandwalesbabynamesstatisticsboys and ...girls), Open Government Licence v3.0.
              Only the 2010s and 2020s: the earlier years are .xls files with the same top lists.
first-fr.bin  France: INSEE, Fichier des prénoms (nat2021.csv, 1900 to 2021), Licence Ouverte 2.0.
first-ie.bin  Ireland: Central Statistics Office, Irish Babies' Names (VSA50 boys, VSA60 girls, 1964 to the latest year; names given
              to three or more babies), CC BY 4.0.
first-no.bin  Norway: Statistics Norway, table 10467 (names given to four or more babies a year, 1880 onwards; the lists begin in
              the 1940s), CC BY 4.0.
              All four in the same line format as first.bin, built by tools/gen_first_names.py, which says what to give it.
              Only first names: surnames are packed for the United States alone.
